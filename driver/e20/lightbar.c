// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

#include "bar_effect.h"

/* This is the AC lightbar, independent of the keyboard and profile LED.
 * Preserve the adjacent red intensity and every other bit in the WMI request.
 */
static int e20_bar_read(struct e20 *ec, u16 *pair)
{
	u16 support;
	int ret;

	if (ec->blocked || ec->trial.pending)
		return -EBUSY;
	if (!e20_ac())
		return -ENODEV;
	ret = e20_read(ec, 0x0765, &support);
	if (ret)
		return ret;
	if (!(support & E20_HAS_BAR))
		return -EOPNOTSUPP;
	return e20_read(ec, E20_LIGHTBAR, pair);
}

#include "bar_logic.h"


static ssize_t xmg_lightbar_show(struct device *dev, struct device_attribute *attr,
				  char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u16 pair;
	int ret;

	e20_lock(ec);
	ret = e20_bar_read(ec, &pair);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%s\n", pair & E20_BAR_OFF ? "off" : "on");
}

static int e20_bar_set(struct e20 *ec, bool on)
{
	u8 request[E20_LEN] = { E20_LIGHTBAR & 0xff, E20_LIGHTBAR >> 8 };
	u8 data[E20_LEN], mode;
	u16 before, check, after;
	int ret;

	if (ec->blocked || ec->trial.pending)
		return -EBUSY;
	ret = e20_check(ec);
	if (ret)
		return ret;
	ret = e20_mode(ec, &mode);
	if (ret)
		return ret;
	if (mode & E20_BOOST)
		return -EBUSY;
	ret = e20_bar_read(ec, &before);
	if (ret)
		return ret;
	after = on ? before & ~E20_BAR_OFF : before | E20_BAR_OFF;
	if (after == before)
		return 0;
	request[2] = after & 0xff;
	request[3] = after >> 8;
	ret = e20_read(ec, E20_LIGHTBAR, &check);
	if (ret)
		return ret;
	if (check != before || !e20_ac())
		return -EAGAIN;
	ret = e20_invoke(ec, request, data);
	if (ret)
		return ret;
	if (memcmp(data, request, 6))
		return -EIO;
	ret = e20_read(ec, E20_LIGHTBAR, &check);
	if (ret)
		return ret;
	return check == after ? 0 : -EIO;
}

static ssize_t xmg_lightbar_store(struct device *dev, struct device_attribute *attr,
				   const char *buf, size_t count)
{
	struct e20 *ec = dev_get_drvdata(dev);
	bool on;
	int ret;

	if (!e20_controls || !capable(CAP_SYS_ADMIN))
		return -EPERM;
	if (memchr(buf, '\0', count))
		return -EINVAL;
	if (sysfs_streq(buf, "on"))
		on = true;
	else if (sysfs_streq(buf, "off"))
		on = false;
	else
		return -EINVAL;
	e20_lock(ec);
	ret = e20_bar_set(ec, on);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return count;
}
DEVICE_ATTR_RW(xmg_lightbar);

static ssize_t xmg_bar_style_show(struct device *dev, struct device_attribute *attr,
				   char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u8 values[4];
	int ret;

	e20_lock(ec);
	ret = ec->trial.pending ? -EBUSY : e20_bar_channels(ec, values);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%s %02x%02x%02x\n", e20_bar_effect(values[0]),
			  values[1], values[2], values[3]);
}

static ssize_t xmg_bar_style_store(struct device *dev, struct device_attribute *attr,
				    const char *buf, size_t count)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u8 rgb[3];
	bool sequence;
	int ret;

	if (!e20_controls || !capable(CAP_SYS_ADMIN))
		return -EPERM;
	if (memchr(buf, '\0', count))
		return -EINVAL;
	sequence = sysfs_streq(buf, "rainbow");
	if (!sequence && !e20_decode(buf, count, "rgb:", rgb, 3))
		return -EINVAL;
	e20_lock(ec);
	ret = (ec->blocked || ec->trial.pending) ? -EBUSY :
		e20_bar_apply(ec, sequence ? NULL : rgb);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return count;
}
DEVICE_ATTR_RW(xmg_bar_style);

/* Preserve the v1 switch and style attributes for older userspace.
 * The new snapshot uses only the same AC lightbar reads.
 */
static ssize_t xmg_bar_details_show(struct device *dev, struct device_attribute *attr,
				    char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u8 values[4];
	int ret;

	e20_lock(ec);
	ret = ec->trial.pending ? -EBUSY : e20_bar_channels(ec, values);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "v1 %02x %d %s %02x%02x%02x\n", values[0],
			  e20_bar_supported(values[0]), e20_bar_effect(values[0]),
			  values[1], values[2], values[3]);
}
DEVICE_ATTR_RO(xmg_bar_details);

/* The original on/off ABI remains unchanged for existing helpers. */
static ssize_t xmg_lightbar_info_show(struct device *dev, struct device_attribute *attr,
				       char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	u16 pair;
	int ret;

	e20_lock(ec);
	ret = e20_bar_read(ec, &pair);
	mutex_unlock(&ec->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%s\n", e20_bar_effect(pair));
}
DEVICE_ATTR_RO(xmg_lightbar_info);
