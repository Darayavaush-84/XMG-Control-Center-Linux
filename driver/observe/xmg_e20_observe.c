// SPDX-License-Identifier: GPL-2.0-only
/* Temporary, read-only measurement of the E20 controller via its WMI device.
 * No raw address interface, output commands, automatic loading or polling.
 */
#include <linux/device.h>
#include <linux/dmi.h>
#include <linux/err.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/slab.h>
#include <linux/wmi.h>

#define E20_GUID "ABBC0F6F-8EA1-11D1-00A0-C90629100000"
#define E20_PROJECT 0x0f

struct e20 {
	struct mutex lock;
	struct wmi_device *wdev;
};

static const struct item {
	const char *key;
	u16 reg;
} items[] = {
	{ "project", 0x0740 },
	{ "temperature", 0x043e },
	{ "control", 0x0751 },
	{ "app_state", 0x0741 },
	{ "pl1", 0x0783 }, { "pl2", 0x0784 }, { "pl4", 0x0785 },
	{ "features", 0x0765 }, { "switches", 0x0768 },
	{ "fan_flags", 0x078e },
	{ "primary_hi", 0x0464 }, { "primary_lo", 0x0465 },
	{ "primary_check", 0x0464 },
	{ "secondary_hi", 0x046c }, { "secondary_lo", 0x046d },
	{ "secondary_alt", 0x046b }, { "secondary_check", 0x046c },
	{ "control_check", 0x0751 }, { "project_check", 0x0740 },
};

#define E20_LEN 40
#include "../e20/wmi_transport.h"

static ssize_t xmg_observe_show(struct device *dev, struct device_attribute *attr,
				char *buf)
{
	struct e20 *ec = dev_get_drvdata(dev);
	int ret, pos = 0;
	size_t i;
	u16 value;

	if (!mutex_trylock(&ec->lock))
		return -EBUSY;

	for (i = 0; i < ARRAY_SIZE(items); i++) {
		ret = e20_wire_read(ec, items[i].reg, &value);
		if (ret)
			goto finish;
		if (items[i].reg == 0x0740 && (value & 0xff) != E20_PROJECT) {
			ret = -ENODEV;
			goto finish;
		}
		pos += sysfs_emit_at(buf, pos, "%s=%04x%c", items[i].key,
				     value, i + 1 == ARRAY_SIZE(items) ? '\n' : ' ');
	}
	ret = pos;
finish:
	mutex_unlock(&ec->lock);
	return ret;
}
static DEVICE_ATTR_ADMIN_RO(xmg_observe);

static struct attribute *e20_attrs[] = {
	&dev_attr_xmg_observe.attr, NULL,
};

static const struct attribute_group e20_group = { .attrs = e20_attrs };

static int e20_probe(struct wmi_device *dev, const void *context)
{
	struct e20 *ec;
	u16 project;
	int ret;

	if (!dmi_match(DMI_SYS_VENDOR, "SchenkerTechnologiesGmbH") ||
	    !dmi_match(DMI_PRODUCT_NAME, "XMG NEO (CML/E20)") ||
	    !dmi_match(DMI_BOARD_NAME, "GMxMPxW") ||
	    !dmi_match(DMI_BOARD_VENDOR, "NB02") ||
	    !dmi_match(DMI_BIOS_VERSION, "N.1.06") ||
	    !dmi_match(DMI_EC_FIRMWARE_RELEASE, "1.18") ||
	    wmidev_instance_count(dev) != 10)
		return -ENODEV;

	ec = devm_kzalloc(&dev->dev, sizeof(*ec), GFP_KERNEL);
	if (!ec)
		return -ENOMEM;
	ec->wdev = dev;
	mutex_init(&ec->lock);
	dev_set_drvdata(&dev->dev, ec);

	ret = e20_wire_read(ec, items[0].reg, &project);
	if (ret)
		return dev_err_probe(&dev->dev, ret, "WMI read not confirmed\n");
	if ((project & 0xff) != E20_PROJECT)
		return dev_err_probe(&dev->dev, -ENODEV, "Unexpected project ID\n");
	return devm_device_add_group(&dev->dev, &e20_group);
}

static const struct wmi_device_id e20_ids[] = {
	{ E20_GUID, NULL }, {}
};
static struct wmi_driver e20_driver = {
	.driver = { .name = "xmg-e20-observe", .suppress_bind_attrs = true },
	.id_table = e20_ids,
	.no_singleton = true,
	.probe = e20_probe,
};
module_wmi_driver(e20_driver);

MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("XMG NEO E20 read-only WMI sensor verification");

MODULE_VERSION("0.4.0");
