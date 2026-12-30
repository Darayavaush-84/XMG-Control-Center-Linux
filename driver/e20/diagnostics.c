// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

#include "telemetry.h"

/* Passive snapshot. Do not count this reader or issue a WMI request. */
static ssize_t xmg_stats_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	struct e20_stats s;

	mutex_lock(&ec->lock);
	s = ec->stats;
	mutex_unlock(&ec->lock);
	return sysfs_emit(buf,
			  "v1 reads=%llu writes=%llu errors=%llu wire_ns=%llu wire_peak_ns=%llu"
			  " locks=%llu wait_ns=%llu wait_peak_ns=%llu retries=%llu recoveries=%llu\n",
			  s.wire.count - s.writes, s.writes, s.errors,
			  s.wire.total_ns, s.wire.peak_ns, s.wait.count, s.wait.total_ns,
			  s.wait.peak_ns, s.retries, s.recoveries);
}
DEVICE_ATTR_RO(xmg_stats);

/* Read-only hints for comparing a key press with software selection.
 * No profile LED writes, tables, fan targets or AP-present flag. These fields
 * have different meanings on different generations. They are diagnostic
 * values, not the measured position of the physical indicator.
 */
static ssize_t xmg_indicators_show(struct device *dev, struct device_attribute *attr,
				   char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u16 led, keyboard, fan, bios, flags;
	u8 before, after;
	int ret;

	e20_lock(ec);
	ret = ec->blocked || ec->trial.pending ? -EBUSY : e20_mode(ec, &before);
	if (!ret)
		ret = e20_read(ec, 0x07a5, &led);
	if (!ret)
		ret = e20_read(ec, 0x078c, &keyboard);
	if (!ret)
		ret = e20_read(ec, 0x0782, &fan);
	if (!ret)
		ret = e20_read(ec, 0x07a3, &bios);
	if (!ret)
		ret = e20_read(ec, 0x0741, &flags);
	if (!ret)
		ret = e20_mode(ec, &after);
	if (!ret && before != after)
		ret = -EAGAIN;
	if (!ret)
		ret = sysfs_emit(buf,
				 "mode=%02x led_bits=%u oem=%02x sync_bit=%u level=%u fan_options=%02x bios_fan=%02x control=%02x\n",
				 before, led & 3, led & 0x94, (led >> 8) & 1,
				 (keyboard >> 2) & 3, fan & 0x1f, bios & 0x60, flags & 0x21);
	mutex_unlock(&ec->lock);
	return ret;
}
DEVICE_ATTR_RO(xmg_indicators);

static ssize_t xmg_battery_info_show(struct device *dev, struct device_attribute *attr,
				     char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	struct e20_pack pack;
	int ret;

	e20_lock(ec);
	ret = ec->trial.pending ? -EBUSY : e20_collect_battery(ec, &pack);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "v1 design=%u full=%u cycn=%u\n",
			  pack.design, pack.full, pack.counter);
}
DEVICE_ATTR_RO(xmg_battery_info);

static ssize_t xmg_telemetry_show(struct device *dev, struct device_attribute *attr,
				  char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	struct e20_sample s;
	int ret;

	e20_lock(ec);
	ret = ec->trial.pending ? -EBUSY : e20_collect(ec, &s);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	ret = sysfs_emit(buf, "v1 mode=%02x ac=%u flags=%02x pl1=%u pl2=%u family=%04x variant=%u",
			 s.mode, s.ac, s.flags, s.pl1, s.pl2, s.family, s.variant);
	ret += sysfs_emit_at(buf, ret, " cpu=%u gpu=%u cpu_step=%u gpu_step=%u cpu_request=%u gpu_request=%u",
			     s.cpu, s.gpu, s.cpu_step, s.gpu_step, s.cpu_request, s.gpu_request);
	ret += sysfs_emit_at(buf, ret, " target=%u spinup=%u cooldown=%u rpm1=%u rpm2=%u startup=%u power_wait=%u",
			     s.target, s.spinup, s.cooldown, s.rpm1, s.rpm2, s.startup, s.power_wait);
	ret += sysfs_emit_at(buf, ret, " gpu_misses=%u gpu_skip=%u cpu_code=%02x gpu_code=%02x limit_code=%02x",
			     s.gpu_misses, s.gpu_skip, s.cpu_code, s.gpu_code, s.limit_code);
	return ret + sysfs_emit_at(buf, ret, " cap1=%u cap2=%u\n", s.cap1, s.cap2);
}
DEVICE_ATTR_RO(xmg_telemetry);
