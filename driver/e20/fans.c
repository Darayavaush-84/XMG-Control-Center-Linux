// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

#include "curves.h"

int e20_end_trial(struct e20 *ec, const char *reason)
{
	return e20_curve_end(ec, &ec->trial, reason);
}

void e20_schedule(struct e20 *ec)
{
	unsigned long delay = HZ, now = jiffies;

	if (!ec->trial.pending || ec->blocked)
		return;
	if (ec->trial.active) {
		if (time_before(now, ec->trial.deadline))
			delay = min_t(unsigned long, HZ, ec->trial.deadline - now);
		else
			delay = 0;
	}
	mod_delayed_work(system_dfl_wq, &ec->watchdog, delay);
}

void e20_watchdog(struct work_struct *work)
{
	struct e20 *ec = container_of(to_delayed_work(work), struct e20, watchdog);

	e20_lock(ec);
	if (!ec->blocked && ec->trial.pending) {
		bool retry = !ec->trial.active;

		if (retry)
			ec->stats.retries++;
		if (e20_curve_tick(ec, &ec->trial))
			dev_err_ratelimited(&ec->wdev->dev, "Retrying curve rollback\n");
		else if (retry && !ec->trial.pending)
			ec->stats.recoveries++;
		e20_schedule(ec);
	}
	mutex_unlock(&ec->lock);
}

int e20_emit_trial(const struct e20_trial *t, char *buf, int at)
{
	unsigned long now = jiffies;

	if (!t->pending)
		return sysfs_emit_at(buf, at, "idle");
	if (!t->active || time_after_eq(now, t->deadline))
		return sysfs_emit_at(buf, at, "recovering");
	return sysfs_emit_at(buf, at, "active %lu %u %u %u %u %u",
			     DIV_ROUND_UP(t->deadline - now, HZ),
			     t->point[0].next / 2, t->point[1].next / 2,
			     t->point[2].next / 2, t->point[3].next / 2,
			     t->point[4].next / 2);
}

static ssize_t xmg_curve_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	int ret;

	e20_lock(ec);
	ret = ec->blocked ? -EBUSY : e20_emit_trial(&ec->trial, buf, 0);
	mutex_unlock(&ec->lock);
	if (ret < 0)
		return ret;
	return ret + sysfs_emit_at(buf, ret, "\n");
}

static ssize_t xmg_curve_store(struct device *dev, struct device_attribute *attr,
			       const char *buf, size_t count)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u8 points[E20_POINTS];
	bool restore;
	int ret;

	if (!e20_controls || !capable(CAP_SYS_ADMIN))
		return -EPERM;
	if (memchr(buf, '\0', count))
		return -EINVAL;
	restore = sysfs_streq(buf, "restore");
	if (!restore && !e20_decode(buf, count, "trial:", points, E20_POINTS))
		return -EINVAL;
	e20_lock(ec);
	if (ec->blocked)
		ret = -EBUSY;
	else if (restore)
		ret = e20_curve_release(ec, &ec->trial);
	else
		ret = e20_curve_start(ec, &ec->trial, points);
	if (restore || ret != -EBUSY)
		e20_schedule(ec);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return count;
}
DEVICE_ATTR_RW(xmg_curve);

/* No WMI transactions. The timestamp counts seconds since boot including
 * suspend, on the same timeline as /proc/uptime. "none" also covers a new
 * active trial before the first release attempt.
 */
int e20_emit_event(const struct e20_trial *t, char *buf, int at)
{
	const struct e20_curve_event *event = &t->event;

	if (!event->reason)
		return sysfs_emit_at(buf, at, "v1 none\n");
	return sysfs_emit_at(buf, at, "v1 %s %llu %u %u\n", event->reason, event->at,
			     event->attempts, t->pending);
}

static ssize_t xmg_curve_event_show(struct device *dev, struct device_attribute *attr,
				    char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	int ret;

	e20_lock(ec);
	ret = e20_emit_event(&ec->trial, buf, 0);
	mutex_unlock(&ec->lock);
	return ret;
}
DEVICE_ATTR_RO(xmg_curve_event);

/* Manual read only. A positive result is informational, never a token for a
 * later command. The store and watchdog always re-evaluate the full guard.
 */
static ssize_t xmg_curve_check_show(struct device *dev, struct device_attribute *attr,
				     char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	const char *reason;
	int ret;

	if (!e20_controls)
		return sysfs_emit(buf, "readonly\n");
	e20_lock(ec);
	if (ec->blocked || ec->trial.pending) {
		mutex_unlock(&ec->lock);
		return sysfs_emit(buf, "busy\n");
	}
	if (ec->last_preflight && time_before(jiffies, ec->last_preflight + 3 * HZ)) {
		mutex_unlock(&ec->lock);
		return -EAGAIN;
	}
	ec->last_preflight = jiffies;
	ret = e20_curve_guard(ec, false);
	mutex_unlock(&ec->lock);
	reason = e20_curve_reason(ret);
	if (!reason)
		return ret;
	return sysfs_emit(buf, "%s\n", reason);
}
DEVICE_ATTR_RO(xmg_curve_check);
