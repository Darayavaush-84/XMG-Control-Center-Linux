/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef XMG_E20_PROFILE_LOGIC_H
#define XMG_E20_PROFILE_LOGIC_H

/* Only canonical profile IDs can travel in a request. B0 is a transient,
 * read-only form of Balanced and must pass e20_mode's additional checks.
 */
static int e20_profile_id(const char *text, size_t length, u8 *id)
{
	static const u8 modes[] = { E20_BALANCED, E20_ENTHUSIAST, E20_OVERBOOST };
	size_t i;

	for (i = 0; i < ARRAY_SIZE(modes); i++) {
		const char *name = e20_name(modes[i]);

		if (strlen(name) == length && !memcmp(text, name, length)) {
			*id = modes[i];
			return 0;
		}
	}
	return -EINVAL;
}

static int e20_parse_profiles(const char *buf, size_t count, u8 *expected, u8 *target)
{
	const char *sep = memchr(buf, ':', count);

	if (count && buf[count - 1] == '\n')
		count--;
	if (!sep || e20_profile_id(buf, sep - buf, expected))
		return -EINVAL;
	return e20_profile_id(sep + 1, count - (sep + 1 - buf), target);
}

/* The legacy wire format always requires AC. Battery commands are explicit
 * and only valid at the observed E20 battery envelope. Never derive the mode
 * from this common PL pair or program the limits themselves.
 */
static int e20_profile_check(struct e20 *ec, bool battery)
{
	u16 pair;
	int ret;

	if (!battery)
		return e20_check(ec);
	if (!e20_on_battery())
		return -ENODEV;
	ret = e20_owner_check(ec);
	if (ret)
		return ret;
	ret = e20_read(ec, 0x046a, &pair);
	if (ret)
		return ret;
	return pair == (50 | (50 << 8)) ? 0 : -EAGAIN;
}

/* Compare the caller's observation inside the same critical section used
 * for dispatch. A key press after the last EC read is outside this lock.
 * Never retry a write, including a failed echo or readback.
 */
static int e20_switch_profile(struct e20 *ec, u8 expected, u8 target, bool battery)
{
	u8 request[E20_LEN] = { E20_CONTROL & 0xff, E20_CONTROL >> 8,
				target, E20_NEIGHBOUR };
	unsigned long until = jiffies + E20_CHECK_TIME;
	u8 data[E20_LEN], before, after;
	u16 pair;
	int ret;

	if (!e20_name(expected) || !e20_name(target) ||
	    expected == E20_BOOT_BALANCED || target == E20_BOOT_BALANCED)
		return -EINVAL;
	ret = e20_profile_check(ec, battery);
	if (ret)
		return ret;
	ret = e20_mode(ec, &before);
	if (ret)
		return ret;
	if (before & E20_BOOST)
		return -EBUSY;
	if ((before == E20_BOOT_BALANCED ? E20_BALANCED : before) != expected)
		return -EAGAIN;
	if (target == expected)
		return 0;
	ret = e20_read(ec, 0x0490, &pair);
	if (ret)
		return ret;
	if (!!(pair & 1) == battery)
		return -ENODEV;
	/* Recheck project and control ownership, then do the raw profile
	 * read last, including after the B0 limits read above.
	 */
	ret = e20_profile_check(ec, battery);
	if (ret)
		return ret;
	ret = e20_read(ec, E20_CONTROL, &pair);
	if (ret)
		return ret;
	if (pair != ((E20_NEIGHBOUR << 8) | before) ||
	    !(battery ? e20_on_battery() : e20_ac()))
		return -EAGAIN;
	if (time_after_eq(jiffies, until))
		return -ETIMEDOUT;
	ret = e20_invoke(ec, request, data);
	if (ret)
		return ret;
	if (memcmp(data, request, 6))
		return -EIO;
	ret = e20_mode(ec, &after);
	if (ret)
		return ret;
	if (after != target)
		return -EIO;
	return (battery ? e20_on_battery() : e20_ac()) ? 0 : -EAGAIN;
}

#endif
