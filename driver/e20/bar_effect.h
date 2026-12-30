/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef XMG_E20_BAR_EFFECT_H
#define XMG_E20_BAR_EFFECT_H

static const char *e20_bar_effect(u16 pair)
{
	if (pair & E20_BAR_OFF)
		return "off";
	if (pair & 2)
		return "conditional";
	return pair & 0x80 ? "sequence" : "fixed";
}

#endif
