// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

/* Single display frame. The statuses of a trial and its last release are
 * copied under the same lock as the fan readings. Never use as a command
 * precondition. xmg_status remains a separate, uncached read.
 */
static ssize_t xmg_monitor_show(struct device *dev, struct device_attribute *attr,
				char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	struct e20_cache *c = &ec->cache;
	int ret;

	e20_lock(ec);
	ret = ec->blocked || e20_release_due(ec) ? -EBUSY : e20_read_pair(ec, c, true);
	if (!ret) {
		ret = sysfs_emit(buf, "v1|%s %s %s|%u %u|", e20_name(c->mode & ~E20_BOOST),
				 e20_fan_mode(ec, c->mode), e20_controls ? "rw" : "ro",
				 c->rpm[0], c->rpm[1]);
		ret += e20_emit_trial(&ec->trial, buf, ret);
		ret += sysfs_emit_at(buf, ret, "|");
		ret += e20_emit_event(&ec->trial, buf, ret);
	}
	mutex_unlock(&ec->lock);
	return ret;
}
DEVICE_ATTR_RO(xmg_monitor);

static umode_t e20_visible(const void *data, enum hwmon_sensor_types type,
			   u32 attr, int channel)
{
	if (channel < 0 || channel > 1)
		return 0;
	if ((type == hwmon_fan && (attr == hwmon_fan_input || attr == hwmon_fan_label)) ||
	    (type == hwmon_temp && (attr == hwmon_temp_input || attr == hwmon_temp_label)))
		return 0444;
	return 0;
}

static int e20_label(struct device *dev, enum hwmon_sensor_types type,
		     u32 attr, int channel, const char **str)
{
	if (channel < 0 || channel > 1)
		return -EOPNOTSUPP;
	if (type == hwmon_fan && attr == hwmon_fan_label)
		*str = channel ? "Ventola 2" : "Ventola 1";
	else if (type == hwmon_temp && attr == hwmon_temp_label)
		*str = channel ? "GPU (EC)" : "CPU (EC)";
	else
		return -EOPNOTSUPP;
	return 0;
}

static int e20_hwmon_read(struct device *dev, enum hwmon_sensor_types type,
			  u32 attr, int channel, long *val)
{
	struct e20 *ec = dev_get_drvdata(dev);
	int ret;

	if (channel < 0 || channel > 1)
		return -EOPNOTSUPP;
	e20_lock(ec);
	if (ec->blocked || e20_release_due(ec))
		ret = -EBUSY;
	else if (type == hwmon_fan && attr == hwmon_fan_input) {
		ret = e20_read_pair(ec, &ec->cache, false);
		if (!ret)
			*val = ec->cache.rpm[channel];
	} else if (type == hwmon_temp && attr == hwmon_temp_input)
		ret = ec->trial.pending ? -EBUSY :
			e20_temperature(ec, &ec->cache, channel, val);
	else
		ret = -EOPNOTSUPP;
	mutex_unlock(&ec->lock);
	return ret;
}

static const struct hwmon_ops e20_ops = {
	.is_visible = e20_visible,
	.read = e20_hwmon_read,
	.read_string = e20_label,
};
static const struct hwmon_channel_info * const e20_info[] = {
	HWMON_CHANNEL_INFO(fan, HWMON_F_INPUT | HWMON_F_LABEL,
			   HWMON_F_INPUT | HWMON_F_LABEL),
	HWMON_CHANNEL_INFO(temp, HWMON_T_INPUT | HWMON_T_LABEL,
			   HWMON_T_INPUT | HWMON_T_LABEL),
	NULL,
};
const struct hwmon_chip_info e20_chip = {
	.ops = &e20_ops,
	.info = e20_info,
};
