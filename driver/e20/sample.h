/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef XMG_E20_SAMPLE_H
#define XMG_E20_SAMPLE_H

/* Only display clients may consume these samples. CLOCK_BOOTTIME is used
 * for the trial event, jiffies for the short, suspend-invalidated cache.
 */
struct e20_cache {
	unsigned long fans_at, temp_at[2];
	u16 rpm[2];
	u8 mode, temp[2];
	bool fans_valid, with_mode, temp_valid[2];
};

static inline void e20_invalidate(struct e20_cache *cache)
{
	*cache = (struct e20_cache){ 0 };
}

static inline bool e20_fresh(unsigned long then, bool valid)
{
	return valid && time_before(jiffies, then + HZ);
}

/* Read both tachometers in one session, even if hwmon only asked for
 * channel one. For the app also bracket the pair with the raw mode.
 * Never attach an old untagged hwmon pair to a freshly observed mode.
 */
static inline int e20_read_pair(struct e20 *ec, struct e20_cache *c, bool monitor)
{
	unsigned long start = jiffies;
	bool power = false;
	u8 before = 0, after;
	u16 a, b;
	int ret;

	if (e20_fresh(c->fans_at, c->fans_valid) && (!monitor || c->with_mode))
		return 0;
	c->fans_valid = false;
	if (monitor) {
		power = e20_ac();
		ret = e20_mode(ec, &before);
		if (ret)
			return ret;
	}
	ret = e20_read(ec, 0x0464, &a);
	if (!ret)
		ret = e20_read(ec, 0x046c, &b);
	if (ret)
		return ret;
	if (swab16(a) > 12000 || swab16(b) > 12000)
		return -ERANGE;
	if (monitor) {
		ret = e20_mode(ec, &after);
		if (ret)
			return ret;
		/* B0 was validated by a separate limits read. Check the
		 * raw mode once more in case Q changed it during that read.
		 */
		if (after == E20_BOOT_BALANCED) {
			u16 pair;

			ret = e20_read(ec, E20_CONTROL, &pair);
			if (ret)
				return ret;
			if (pair != ((E20_NEIGHBOUR << 8) | after))
				return -EAGAIN;
		}
		if (after != before || power != e20_ac())
			return -EAGAIN;
	}
	if (time_after_eq(jiffies, start + HZ))
		return -ETIMEDOUT;
	c->rpm[0] = swab16(a);
	c->rpm[1] = swab16(b);
	c->mode = before;
	c->with_mode = monitor;
	c->fans_at = start;
	c->fans_valid = true;
	return 0;
}

/* GC6I can suppress the temperature update. After missed transfers the EC
 * may present 32 instead. Do not query or wake the discrete GPU directly.
 */
static inline int e20_gpu_valid(struct e20 *ec)
{
	u16 skip, misses;
	int ret = e20_read(ec, 0x045b, &skip);

	if (!ret)
		ret = e20_read(ec, 0x069d, &misses);
	if (ret)
		return ret;
	return (skip & BIT(3)) || (u8)misses ? -ENODATA : 0;
}

static inline int e20_temperature(struct e20 *ec, struct e20_cache *c,
				  int channel, long *val)
{
	unsigned long start = jiffies;
	u16 pair;
	int ret;

	if (channel < 0 || channel > 1)
		return -EOPNOTSUPP;
	if (!e20_fresh(c->temp_at[channel], c->temp_valid[channel])) {
		c->temp_valid[channel] = false;
		ret = channel ? e20_gpu_valid(ec) : 0;
		if (!ret)
			ret = e20_read(ec, channel ? 0x044f : 0x043e, &pair);
		if (!ret && channel)
			ret = e20_gpu_valid(ec);
		if (ret)
			return ret;
		if (!(u8)pair || (u8)pair > 125)
			return -ENODATA;
		if (time_after_eq(jiffies, start + HZ))
			return -ETIMEDOUT;
		c->temp[channel] = (u8)pair;
		c->temp_at[channel] = start;
		c->temp_valid[channel] = true;
	}
	*val = c->temp[channel] * 1000L;
	return 0;
}

#endif
