// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

#include "profile_logic.h"

/* This status is also used to authorize changes. Always read fresh. */
static ssize_t xmg_status_show(struct device *dev, struct device_attribute *attr,
			       char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u8 mode;
	int ret;

	e20_lock(ec);
	ret = e20_release_due(ec) ? -EBUSY : e20_mode(ec, &mode);
	if (ret || (ec->cache.with_mode && ec->cache.mode != mode))
		e20_invalidate(&ec->cache);
	if (!ret)
		ret = sysfs_emit(buf, "%s %s %s\n", e20_name(mode & ~E20_BOOST),
				 e20_fan_mode(ec, mode), e20_controls ? "rw" : "ro");
	mutex_unlock(&ec->lock);
	return ret;
}
DEVICE_ATTR_RO(xmg_status);

static ssize_t xmg_command_store(struct device *dev, struct device_attribute *attr,
				 const char *buf, size_t count)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u8 expected, target;
	const char prefix[] = "battery:";
	size_t offset = count >= sizeof(prefix) - 1 &&
		!memcmp(buf, prefix, sizeof(prefix) - 1) ? sizeof(prefix) - 1 : 0;
	int ret;

	if (!e20_controls || !capable(CAP_SYS_ADMIN))
		return -EPERM;
	ret = e20_parse_profiles(buf + offset, count - offset, &expected, &target);
	if (ret)
		return ret;
	e20_lock(ec);
	ret = ec->blocked || ec->trial.pending ? -EBUSY :
		e20_switch_profile(ec, expected, target, offset != 0);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return count;
}
DEVICE_ATTR_WO(xmg_command);
