/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef XMG_E20_BAR_LOGIC_H
#define XMG_E20_BAR_LOGIC_H

static int e20_bar_channels(struct e20 *ec, u8 *values)
{
	u16 first, second, check;
	int ret;

	ret = e20_bar_read(ec, &first);
	if (!ret)
		ret = e20_read(ec, E20_LIGHTBAR + 2, &second);
	if (!ret)
		ret = e20_read(ec, E20_LIGHTBAR, &check);
	if (ret)
		return ret;
	if (check != first || !e20_ac())
		return -EAGAIN;
	values[0] = first;
	values[1] = first >> 8;
	values[2] = second;
	values[3] = second >> 8;
	return 0;
}

static int e20_style_guard(struct e20 *ec)
{
	u8 mode;
	int ret;

	ret = e20_check(ec);
	if (!ret)
		ret = e20_mode(ec, &mode);
	if (ret)
		return ret;
	return mode & E20_BOOST ? -EBUSY : 0;
}

/* In the active AC branch (A27A), bit 1 selects conditional control and
 * bits 4/5 carry its state. Keep those layouts read-only. Bits 0, 3 and 6
 * are not ours. Their boot defaults can differ from the Windows service.
 */
static bool e20_bar_supported(u8 control)
{
	return !(control & (BIT(1) | BIT(4) | BIT(5)));
}

static int e20_bar_apply(struct e20 *ec, const u8 *rgb)
{
	struct e20_change change[4] = { 0 };
	u8 old[4], check[4], next[4];
	int i, ret;

	if (rgb && (!(rgb[0] | rgb[1] | rgb[2]) || rgb[0] > E20_RGB_MAX ||
		    rgb[1] > E20_RGB_MAX || rgb[2] > E20_RGB_MAX))
		return -EINVAL;
	ret = e20_style_guard(ec);
	if (!ret)
		ret = e20_bar_channels(ec, old);
	if (ret)
		return ret;
	if (!e20_bar_supported(old[0]))
		return -EOPNOTSUPP;
	next[0] = old[0] & ~(E20_SEQUENCE | E20_BAR_OFF);
	if (!rgb)
		next[0] |= E20_SEQUENCE;
	memcpy(next + 1, rgb ? rgb : old + 1, 3);
	/* Program channels before enabling the new style. */
	for (i = 3; i >= 0; i--) {
		unsigned long until;
		u16 control;

		if (old[i] == next[i])
			continue;
		until = jiffies + E20_CHECK_TIME;
		ret = e20_style_guard(ec);
		if (!ret)
			ret = e20_bar_read(ec, &control);
		if (ret)
			goto undo;
		if ((u8)control != old[0]) {
			ret = -EAGAIN;
			goto undo;
		}
		change[i].old = old[i];
		change[i].next = next[i];
		/* Recheck AC after the final WMI read. Only rollback may
		 * proceed on battery or after the freshness window. */
		ret = e20_replace_until(ec, E20_LIGHTBAR + i, old[i], next[i],
					&change[i].issued, &until);
		if (ret)
			goto undo;
	}
	ret = e20_bar_channels(ec, check);
	if (!ret && !memcmp(check, next, 4))
		return 0;
	if (!ret)
		ret = -EIO;
undo:
	for (i = 0; i < 4; i++)
		if (e20_undo(ec, E20_LIGHTBAR + i, &change[i]))
			ret = -EIO;
	return ret;
}

#endif
