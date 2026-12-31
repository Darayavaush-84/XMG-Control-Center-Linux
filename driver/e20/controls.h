/* SPDX-License-Identifier: GPL-2.0-only */
/* E20, project 15, EC 1.18 only. The caller serializes all access.
 * The same state machine is exercised by the userspace WMI test harness.
 */
#ifndef XMG_E20_CONTROLS_H
#define XMG_E20_CONTROLS_H

#define E20_AP_REG 0x0741
#define E20_AP BIT(0)
#define E20_CURVE_BASE 0x0743
#define E20_RGB_MAX 36
#define E20_SEQUENCE BIT(7)

#ifndef __KERNEL__
struct e20;
static inline int e20_read(struct e20 *ec, u16 reg, u16 *pair);
static inline int e20_invoke(struct e20 *ec, u8 *request, u8 *answer);
static inline bool e20_ac(void);
static inline int e20_bar_read(struct e20 *ec, u16 *pair);
#endif

static inline const char *e20_name(u8 mode)
{
	switch (mode) {
	case E20_BALANCED:
	case E20_BOOT_BALANCED:
		return "balanced";
	case E20_ENTHUSIAST:
		return "enthusiast";
	case E20_OVERBOOST:
		return "overboost";
	default:
		return NULL;
	}
}

static inline int e20_mode(struct e20 *ec, u8 *mode)
{
	u16 pair;
	int ret = e20_read(ec, E20_CONTROL, &pair);

	if (ret)
		return ret;
	if (pair >> 8 != E20_NEIGHBOUR || !e20_name(pair & 0xbf))
		return -EPROTO;
	/* At startup the controller can expose 0xb0 with Balanced
	 * limits. Accept only this exact value with the observed 35/60 W pair.
	 * Keep the raw value for state rechecks. Never issue it as a command.
	 */
	if ((pair & 0xbf) == E20_BOOT_BALANCED) {
		u16 limits;

		if ((pair & 0xff) != E20_BOOT_BALANCED)
			return -EPROTO;
		ret = e20_read(ec, 0x046a, &limits);
		if (ret)
			return ret;
		if (limits != (35 | (60 << 8)))
			return -EPROTO;
	}
	*mode = pair & 0xff;
	return 0;
}

static inline int e20_owner_check(struct e20 *ec)
{
	u16 value;
	int ret;

	/* Project ID and adjacent AP control byte. Reject manual control/fault. */
	ret = e20_read(ec, 0x0740, &value);
	if (ret)
		return ret;
	if ((value & 0xff) != E20_PROJECT || ((value >> 8) & (E20_AP | BIT(2) | BIT(5))))
		return -EBUSY;
	return 0;
}

static inline int e20_check(struct e20 *ec)
{
	return e20_ac() ? e20_owner_check(ec) : -ENODEV;
}

struct e20_change {
	u8 old, next;
	bool issued;
};

static inline int e20_byte(struct e20 *ec, u16 reg, u8 *value)
{
	u16 pair;
	int ret = e20_read(ec, reg, &pair);

	if (ret)
		return ret;
	*value = pair;
	return 0;
}

/* RKBC returns two bytes. EC bank 1 at EE72..EE8E commits just CMDL.
 * Echo the neighbour unchanged as a precaution. No caller-supplied address.
 * Mark our intent BEFORE dispatch because a lost reply can follow a write.
 */
static inline int e20_replace_until(struct e20 *ec, u16 reg, u8 from, u8 to, bool *issued,
			     const unsigned long *until)
{
	u8 request[E20_LEN] = { reg & 0xff, reg >> 8, to };
	u8 data[E20_LEN], check;
	u16 pair;
	int ret;

	if (!(reg == E20_AP_REG || (reg >= E20_CURVE_BASE && reg <= E20_LIGHTBAR + 3)))
		return -EINVAL;
	if (until && time_after_eq(jiffies, *until))
		return -ETIMEDOUT;
	ret = e20_read(ec, reg, &pair);
	if (ret)
		return ret;
	if (until && !e20_ac())
		return -ENODEV;
	if (until && time_after_eq(jiffies, *until))
		return -ETIMEDOUT;
	if ((u8)pair != from)
		return -EAGAIN;
	if (from == to)
		return 0;
	request[3] = pair >> 8;
	*issued = true;
	ret = e20_invoke(ec, request, data);
	if (ret)
		return ret;
	if (memcmp(data, request, 6))
		return -EIO;
	if (until && time_after_eq(jiffies, *until))
		return -ETIMEDOUT;
	ret = e20_byte(ec, reg, &check);
	if (ret)
		return ret;
	if (until && time_after_eq(jiffies, *until))
		return -ETIMEDOUT;
	return check == to ? 0 : -EIO;
}

/* Rollback remains possible after unplugging or after a deadline. */
static inline int e20_replace(struct e20 *ec, u16 reg, u8 from, u8 to, bool *issued)
{
	return e20_replace_until(ec, reg, from, to, issued, NULL);
}

static inline int e20_undo(struct e20 *ec, u16 reg, struct e20_change *value)
{
	bool issued = false;
	u8 actual;
	int ret;

	if (!value->issued)
		return 0;
	ret = e20_byte(ec, reg, &actual);
	if (ret)
		return ret;
	/* Leave any subsequent, different selection alone. */
	if (actual == value->next) {
		ret = e20_replace(ec, reg, actual, value->old, &issued);
		if (ret)
			return ret;
	}
	value->issued = false;
	return 0;
}

#define E20_POINTS 5
#define E20_TRIAL_TIME (30 * HZ)
#define E20_CHECK_TIME (2 * HZ)

struct e20_curve_event {
	const char *reason;
	unsigned long long at;
	unsigned int attempts;
};

struct e20_trial {
	struct e20_change point[E20_POINTS];
	unsigned long deadline;
	bool pending, armed, active;
	struct e20_curve_event event;
};

#endif
