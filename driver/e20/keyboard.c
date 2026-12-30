// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

#include "keyboard_logic.h"

static ssize_t xmg_keyboard_idle_show(struct device *dev,
				      struct device_attribute *attr, char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	struct e20_keyboard kb;
	int ret;

	e20_lock(ec);
	ret = ec->blocked || ec->trial.pending ? -EBUSY :
		e20_keyboard_read(ec, &kb);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "v1 ticks=%u state=%u index=%u ap=%u asleep=%u fault=%u\n",
			  kb.ticks, kb.state, kb.index, kb.flags & 1,
			  (kb.flags >> 2) & 1, (kb.flags >> 5) & 1);
}
DEVICE_ATTR_ADMIN_RO(xmg_keyboard_idle);

void e20_keyboard_work(struct work_struct *work)
{
	struct e20 *ec = container_of(to_delayed_work(work), struct e20, keyboard_work);
	unsigned long delay = 120 * HZ;
	bool issued;
	int ret;

	e20_lock(ec);
	if (!e20_controls || !ec->keepawake || ec->blocked || ec->keyboard_dark)
		goto out;
	if (!ec->trial.pending) {
		ret = e20_keyboard_refresh(ec, &issued);
		delay = e20_keyboard_delay(ret, issued, &ec->keyboard_failures);
		if (!delay) {
			ec->keepawake = false;
			ec->keyboard_error = true;
			dev_warn(&ec->wdev->dev, "Keyboard timer suspended (%d)\n", ret);
			goto out;
		}
	}
	mod_delayed_work(system_dfl_wq, &ec->keyboard_work, delay);
out:
	mutex_unlock(&ec->lock);
}

static ssize_t xmg_keyboard_keepawake_show(struct device *dev,
					   struct device_attribute *attr, char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	const char *status;

	e20_lock(ec);
	status = !e20_controls ? "readonly" : ec->keyboard_error ? "error" :
		ec->keepawake ? "on" : "off";
	mutex_unlock(&ec->lock);
	return sysfs_emit(buf, "%s\n", status);
}

static ssize_t xmg_keyboard_keepawake_store(struct device *dev,
					    struct device_attribute *attr,
					    const char *buf, size_t count)
{
	struct e20 *ec = dev_get_drvdata(dev);
	bool on;

	if (!e20_controls || !capable(CAP_SYS_ADMIN))
		return -EPERM;
	if (memchr(buf, '\0', count))
		return -EINVAL;
	on = sysfs_streq(buf, "on");
	if (!on && !sysfs_streq(buf, "off"))
		return -EINVAL;
	e20_lock(ec);
	if (on && ec->blocked) {
		mutex_unlock(&ec->lock);
		return -EBUSY;
	}
	if (ec->keepawake != on || ec->keyboard_error) {
		ec->keepawake = on;
		ec->keyboard_error = false;
		ec->keyboard_failures = 0;
		ec->keyboard_dark = false;
		if (on)
			mod_delayed_work(system_dfl_wq, &ec->keyboard_work, 0);
		else
			cancel_delayed_work(&ec->keyboard_work);
	}
	mutex_unlock(&ec->lock);
	return count;
}
DEVICE_ATTR_RW(xmg_keyboard_keepawake);

/* The EC's wake index is not ITE brightness. A confirmed ITE off
 * command can pause the worker. A hint cannot authorize a timer or
 * clear an error, alter the module option or issue a hardware command.
 * Forget it on resume and explicit reconfiguration.
 */
static ssize_t xmg_keyboard_hint_show(struct device *dev, struct device_attribute *attr,
				      char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	bool dark;

	e20_lock(ec);
	dark = ec->keyboard_dark;
	mutex_unlock(&ec->lock);
	return sysfs_emit(buf, "%s\n", dark ? "dark" : "normal");
}

static ssize_t xmg_keyboard_hint_store(struct device *dev, struct device_attribute *attr,
				       const char *buf, size_t count)
{
	struct e20 *ec = dev_get_drvdata(dev);
	bool dark;

	if (!e20_controls || !capable(CAP_SYS_ADMIN))
		return -EPERM;
	if (memchr(buf, '\0', count))
		return -EINVAL;
	dark = sysfs_streq(buf, "dark");
	if (!dark && !sysfs_streq(buf, "normal"))
		return -EINVAL;
	e20_lock(ec);
	if (ec->blocked || !ec->keepawake || ec->keyboard_error) {
		mutex_unlock(&ec->lock);
		return -EBUSY;
	}
	if (ec->keyboard_dark != dark) {
		ec->keyboard_dark = dark;
		if (dark)
			cancel_delayed_work(&ec->keyboard_work);
		else
			mod_delayed_work(system_dfl_wq, &ec->keyboard_work, 5 * HZ);
	}
	mutex_unlock(&ec->lock);
	return count;
}
DEVICE_ATTR_RW(xmg_keyboard_hint);
