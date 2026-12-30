/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef XMG_E20_KEYBOARD_LOGIC_H
#define XMG_E20_KEYBOARD_LOGIC_H

/* E20 1.18, A722. RKBC places the byte at the lower address first.
 * The inactivity counter itself is big endian. These are EC observations,
 * not a measurement of the USB keyboard brightness.
 */
#define E20_IDLE_HIGH 0x08a5
#define E20_IDLE_LIMIT 600

struct e20_keyboard {
	u16 ticks;
	u8 state, flags, index;
};

static int e20_keyboard_read(struct e20 *ec, struct e20_keyboard *kb)
{
	u16 before, after, pair;
	int ret = e20_read(ec, 0x0740, &before);

	if (ret)
		return ret;
	if ((u8)before != E20_PROJECT)
		return -ENODEV;
	ret = e20_read(ec, 0x06e6, &pair);
	if (ret)
		return ret;
	kb->state = (u8)pair;
	ret = e20_read(ec, 0x0826, &pair);
	if (ret)
		return ret;
	kb->index = (u8)pair;
	ret = e20_read(ec, E20_IDLE_HIGH, &pair);
	if (ret)
		return ret;
	kb->ticks = swab16(pair);
	ret = e20_read(ec, 0x0740, &after);
	if (ret)
		return ret;
	if (before != after)
		return -EAGAIN;
	kb->flags = after >> 8;
	return 0;
}

/* A722 compares 08A5:08A6 against 600. Only clear the high byte
 * before timeout. WKBC on this EC commits CMDL alone. Keep the low
 * byte in the request, never touch the AP flag or the wake index.
 */
static int e20_keyboard_refresh(struct e20 *ec, bool *issued)
{
	struct e20_keyboard kb;
	u8 request[E20_LEN] = { E20_IDLE_HIGH & 0xff, E20_IDLE_HIGH >> 8 };
	u8 data[E20_LEN], mode;
	unsigned long start = jiffies;
	u16 pair, ticks;
	int ret;

	*issued = false;
	if (!e20_ac())
		return 0;
	/* Most checks occur while typing. Reject a low counter with one
	 * read, then keep every guard (including a new counter) before WKBC.
	 */
	ret = e20_read(ec, E20_IDLE_HIGH, &pair);
	if (ret || swab16(pair) < 256)
		return ret;
	ret = e20_keyboard_read(ec, &kb);
	if (ret)
		return ret;
	if (kb.index > 4 || kb.ticks > E20_IDLE_LIMIT)
		return -EPROTO;
	if (kb.state != 1 || (kb.flags & (E20_AP | BIT(2) | BIT(5))) ||
	    kb.ticks < 256 || kb.ticks >= E20_IDLE_LIMIT - 5)
		return 0;
	ret = e20_mode(ec, &mode);
	if (ret || (mode & E20_BOOST))
		return ret;
	ret = e20_read(ec, 0x0490, &pair);
	if (ret || !(pair & 1))
		return ret;
	ret = e20_read(ec, E20_IDLE_HIGH, &pair);
	if (ret)
		return ret;
	ticks = swab16(pair);
	if (ticks < kb.ticks || ticks > kb.ticks + 3 ||
	    ticks >= E20_IDLE_LIMIT - 5 || !e20_ac() ||
	    time_after_eq(jiffies, start + 2 * HZ))
		return 0;
	request[3] = pair >> 8;
	*issued = true;
	ret = e20_invoke(ec, request, data);
	if (ret || memcmp(request, data, 6))
		return ret ? ret : -EIO;
	ret = e20_read(ec, E20_IDLE_HIGH, &pair);
	if (ret)
		return ret;
	/* A physical key may reset both bytes between the write and read. */
	ticks = swab16(pair);
	return ticks <= 2 || (ticks >= request[3] && ticks <= request[3] + 2) ?
		0 : -EIO;
}

/* Zero stops the timer and requires an explicit user decision. Never
 * repeat a possibly delivered write. Retry only transient reads, twice.
 */
static inline unsigned long e20_keyboard_delay(int ret, bool issued, unsigned int *failures)
{
	if (!ret) {
		*failures = 0;
		return 120 * HZ;
	}
	if (issued || (ret != -EAGAIN && ret != -EIO && ret != -ETIMEDOUT &&
		       ret != -EBUSY))
		return 0;
	if (*failures < 2) {
		(*failures)++;
		return (*failures == 1 ? 5 : 15) * HZ;
	}
	return 120 * HZ;
}

#endif
