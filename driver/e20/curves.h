/* SPDX-License-Identifier: GPL-2.0-only */
/* Access is serialized by the caller.
 * Only temporary Balanced trials. No power, PWM or temperature setting.
 */
#ifndef XMG_E20_CURVES_H
#define XMG_E20_CURVES_H

static bool e20_valid_points(const u8 *points)
{
	static const u8 minimum[E20_POINTS] = { 30, 30, 36, 45, 60 };
	int i;

	for (i = 0; i < E20_POINTS; i++)
		if (points[i] < minimum[i] || points[i] > 65 ||
		    (i && points[i - 1] > points[i]))
			return false;
	return true;
}

/* Do not infer the cause from a WMI errno. For example, an unavailable
 * transport can return -ENODEV even when the adapter is still connected.
 */
static int e20_curve_fault(const char **reason, const char *why, int error)
{
	if (reason)
		*reason = why;
	return error;
}

static int e20_guard_until(struct e20 *ec, bool armed, unsigned long until,
			   const char **reason)
{
	static const u16 regs[] = {
		0x0740, E20_CONTROL, 0x0490, 0x046a, 0x08e6, 0x08e8,
		0x043e,
		/* Bracket the GPU sample as in hwmon. A recovered link can
		 * clear the miss counter after a substitute 32 was read. */
		0x045b, 0x069d, 0x044f, 0x045b, 0x069d,
		0x0783, 0x0785, 0x078b,
	};
	u16 value;
	int i;

	if (!e20_ac())
		return e20_curve_fault(reason, "power", -ENODEV);
	for (i = 0; i < (int)ARRAY_SIZE(regs); i++) {
		if (e20_read(ec, regs[i], &value))
			return e20_curve_fault(reason, "comm", -EIO);
		if (time_after_eq(jiffies, until))
			return e20_curve_fault(reason, "timeout", -ETIMEDOUT);
		switch (regs[i]) {
		case 0x0740:
			if ((u8)value != E20_PROJECT ||
			    ((value >> 8) & (BIT(5) | BIT(2) | E20_AP)) != (unsigned int)armed)
				return e20_curve_fault(reason, "guard", -EBUSY);
			break;
		case E20_CONTROL:
			if ((value >> 8) != E20_NEIGHBOUR)
				return e20_curve_fault(reason, "guard", -EOPNOTSUPP);
			if ((u8)value != E20_BALANCED && (u8)value != E20_BOOT_BALANCED)
				return e20_curve_fault(reason, "profile", -EPERM);
			break;
		case 0x0490:
			if (!(value & 1))
				return e20_curve_fault(reason, "power", -ENODEV);
			break;
		case 0x046a:
			if (value != (35 | (60 << 8)))
				return e20_curve_fault(reason, "limits", -EAGAIN);
			break;
		case 0x08e6:
			if (swab16(value) != 0x5b8f && swab16(value) != 0x5b9f &&
			    swab16(value) != 0x5baf)
				return e20_curve_fault(reason, "guard", -EOPNOTSUPP);
			break;
		case 0x08e8:
			if ((u8)value != 1 && (u8)value != 2)
				return e20_curve_fault(reason, "guard", -EOPNOTSUPP);
			break;
		case 0x043e:
		case 0x044f:
			if (!(u8)value || (u8)value == 0xff)
				return e20_curve_fault(reason, "sensor", -ENODATA);
			if (regs[i] == 0x043e && (u8)value >= 75)
				return e20_curve_fault(reason, "cpu", -ERANGE);
			if (regs[i] == 0x044f && (u8)value >= 68)
				return e20_curve_fault(reason, "gpu", -ERANGE);
			break;
		case 0x045b:
			if (value & BIT(3))
				return e20_curve_fault(reason, "sensor", -ENODATA);
			break;
		case 0x069d:
			if ((u8)value)
				return e20_curve_fault(reason, "sensor", -ENODATA);
			break;
		case 0x0783:
			if (value)
				return e20_curve_fault(reason, "guard", -EBUSY);
			break;
		default:
			if ((u8)value)
				return e20_curve_fault(reason, "guard", -EBUSY);
			break;
		}
	}
	return e20_ac() ? 0 : e20_curve_fault(reason, "power", -ENODEV);
}

static int e20_curve_guard(struct e20 *ec, bool armed)
{
	return e20_guard_until(ec, armed, jiffies + E20_CHECK_TIME, NULL);
}

static const char *e20_curve_reason(int code)
{
	switch (code) {
	case 0:
		return "ready";
	case -ENODEV:
		return "ac";
	case -EBUSY:
		return "busy";
	case -EPERM:
		return "balanced";
	case -EAGAIN:
		return "limits";
	case -ERANGE:
		return "warm";
	case -ENODATA:
		return "sensor";
	case -EOPNOTSUPP:
		return "layout";
	default:
		return NULL;
	}
}

/* Include the full table and the final profile/AC read in the freshness
 * window. The adapter or Q key can change state during any WMI read.
 */
static int e20_curve_verify(struct e20 *ec, const struct e20_trial *t,
			    unsigned long until, const char **reason)
{
	u16 pair;
	u8 mode;
	int i, ret;

	for (i = 0; i < E20_POINTS; i += 2) {
		if (e20_read(ec, E20_CURVE_BASE + i, &pair))
			return e20_curve_fault(reason, "comm", -EIO);
		if (time_after_eq(jiffies, until))
			return e20_curve_fault(reason, "timeout", -ETIMEDOUT);
		if ((u8)pair != t->point[i].next ||
		    (i + 1 < E20_POINTS && pair >> 8 != t->point[i + 1].next))
			return e20_curve_fault(reason, "table", -EAGAIN);
	}
	ret = e20_mode(ec, &mode);
	if (ret)
		return e20_curve_fault(reason, ret == -EPROTO ? "guard" : "comm", ret);
	if (mode != E20_BALANCED && mode != E20_BOOT_BALANCED)
		return e20_curve_fault(reason, "profile", -EPERM);
	if (mode == E20_BOOT_BALANCED) {
		/* e20_mode reads the limits after B0. A Q press can race
		 * that extra read even when the previous pair is still valid.
		 */
		if (time_after_eq(jiffies, until))
			return e20_curve_fault(reason, "timeout", -ETIMEDOUT);
		if (e20_read(ec, E20_CONTROL, &pair))
			return e20_curve_fault(reason, "comm", -EIO);
		if (pair >> 8 != E20_NEIGHBOUR)
			return e20_curve_fault(reason, "guard", -EOPNOTSUPP);
		if ((u8)pair != mode)
			return e20_curve_fault(reason, "profile", -EPERM);
	}
	if (!e20_ac())
		return e20_curve_fault(reason, "power", -ENODEV);
	if (time_after_eq(jiffies, until))
		return e20_curve_fault(reason, "timeout", -ETIMEDOUT);
	return 0;
}

/* Preserve the first cause even if suspend, manual stop or the watchdog
 * retries a failed rollback later. The record is volatile and read-only.
 */
static int e20_curve_end(struct e20 *ec, struct e20_trial *t, const char *why)
{
	u8 ap;
	int i, ret;
	bool issued = false;

	if (!t->pending)
		return 0;
	t->active = false;
	if (!t->event.reason) {
		t->event.reason = why;
		t->event.at = ktime_get_boottime_seconds();
	}
	if (t->event.attempts != ~0U)
		t->event.attempts++;
	if (!t->armed) {
		for (i = 0; i < E20_POINTS; i++)
			if (t->point[i].issued)
				break;
		if (i == E20_POINTS)
			goto done;
	}
	ret = e20_byte(ec, E20_AP_REG, &ap);
	if (ret)
		return ret;
	/* Drop our AP flag before restoring even one table entry. Never
	 * clear a flag found before our own activation request.
	 */
	if (ap & E20_AP) {
		if (!t->armed)
			return -EBUSY;
		ret = e20_replace(ec, E20_AP_REG, ap, ap & ~E20_AP, &issued);
		if (ret)
			return ret;
	}
	t->armed = false;
	for (i = E20_POINTS - 1; i >= 0; i--) {
		if (!t->point[i].issued)
			continue;
		ret = e20_byte(ec, E20_AP_REG, &ap);
		if (ret || (ap & E20_AP))
			return ret ? ret : -EBUSY;
		ret = e20_undo(ec, E20_CURVE_BASE + i, &t->point[i]);
		if (ret)
			return ret;
	}
done:
	*t = (struct e20_trial){ .event = t->event };
	return 0;
}

static int e20_curve_release(struct e20 *ec, struct e20_trial *t)
{
	return e20_curve_end(ec, t, "manual");
}

static int e20_curve_start(struct e20 *ec, struct e20_trial *t, const u8 *points)
{
	struct e20_trial next = { 0 };
	unsigned long until;
	const char *reason = "start";
	u8 ap;
	int i, ret;

	if (t->pending)
		return -EBUSY;
	if (!e20_valid_points(points))
		return -EINVAL;
	ret = e20_curve_guard(ec, false);
	if (ret)
		return ret;
	until = jiffies + E20_CHECK_TIME;
	for (i = 0; i < E20_POINTS; i++) {
		ret = e20_byte(ec, E20_CURVE_BASE + i, &next.point[i].old);
		if (ret)
			return ret;
		if (time_after_eq(jiffies, until))
			return -ETIMEDOUT;
		next.point[i].next = points[i] * 2;
	}
	*t = next;
	t->pending = true;
	for (i = 0; i < E20_POINTS; i++) {
		struct e20_change *p = &t->point[i];

		if (p->old == p->next)
			continue;
		until = jiffies + E20_CHECK_TIME;
		ret = e20_check(ec);
		if (!ret)
			ret = e20_replace_until(ec, E20_CURVE_BASE + i, p->old,
						p->next, &p->issued, &until);
		if (ret)
			goto undo;
	}
	until = jiffies + E20_CHECK_TIME;
	ret = e20_guard_until(ec, false, until, &reason);
	if (!ret)
		ret = e20_curve_verify(ec, t, until, &reason);
	if (!ret)
		ret = e20_byte(ec, E20_AP_REG, &ap);
	if (ret)
		goto undo;
	if (!e20_ac() || (ap & (BIT(5) | BIT(2) | E20_AP))) {
		ret = -EAGAIN;
		goto undo;
	}
	t->deadline = jiffies + E20_TRIAL_TIME;
	ret = e20_replace_until(ec, E20_AP_REG, ap, ap | E20_AP, &t->armed, &until);
	if (ret)
		goto undo;
	until = jiffies + E20_CHECK_TIME;
	ret = e20_guard_until(ec, true, until, &reason);
	if (!ret)
		ret = e20_curve_verify(ec, t, until, &reason);
	if (!ret && time_before(jiffies, t->deadline)) {
		t->active = true;
		return 0;
	}
undo:
	if (ret == -ETIMEDOUT || !ret)
		reason = "timeout";
	if (e20_curve_end(ec, t, reason))
		return -EIO;
	return ret ? ret : -ETIMEDOUT;
}

static int e20_curve_tick(struct e20 *ec, struct e20_trial *t)
{
	unsigned long until = jiffies + E20_CHECK_TIME;
	const char *reason = "expired";
	int ret;

	if (!t->active)
		return e20_curve_end(ec, t, "start");
	if (time_after_eq(jiffies, t->deadline))
		return e20_curve_end(ec, t, "expired");
	if (time_before(t->deadline, until))
		until = t->deadline;
	ret = e20_guard_until(ec, true, until, &reason);
	if (!ret)
		ret = e20_curve_verify(ec, t, until, &reason);
	if (!ret && time_before(jiffies, t->deadline))
		return 0;
	if (ret == -ETIMEDOUT && time_after_eq(jiffies, t->deadline))
		reason = "expired";
	return e20_curve_end(ec, t, reason);
}

#endif
