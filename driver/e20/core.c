// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

/* XMG NEO CML/E20. Only the validated board/firmware and named commands.
 * No raw EC interface, power-limit writes or start-up changes.
 */
static bool keyboard_keepawake;
module_param(keyboard_keepawake, bool, 0);
MODULE_PARM_DESC(keyboard_keepawake, "Keep keyboard lighting awake on AC with controls enabled");

bool e20_controls;
module_param_named(controls, e20_controls, bool, 0444);
MODULE_PARM_DESC(controls, "Permit administrator-only profile, chassis light and timed fan commands");

static struct attribute *e20_attrs[] = {
	&dev_attr_xmg_status.attr,
	&dev_attr_xmg_stats.attr,
	&dev_attr_xmg_monitor.attr,
	&dev_attr_xmg_keyboard_hint.attr,
	&dev_attr_xmg_lightbar.attr,
	&dev_attr_xmg_command.attr,
	&dev_attr_xmg_indicators.attr,
	&dev_attr_xmg_keyboard_idle.attr,
	&dev_attr_xmg_keyboard_keepawake.attr,
	&dev_attr_xmg_telemetry.attr,
	&dev_attr_xmg_battery_info.attr,
	&dev_attr_xmg_lightbar_info.attr,
	&dev_attr_xmg_curve.attr,
	&dev_attr_xmg_curve_event.attr,
	&dev_attr_xmg_curve_check.attr,
	&dev_attr_xmg_bar_style.attr,
	&dev_attr_xmg_bar_details.attr,
	NULL,
};
static const struct attribute_group e20_group = { .attrs = e20_attrs };

static int e20_probe(struct wmi_device *dev, const void *context)
{
	struct device *hwmon;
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
	INIT_DELAYED_WORK(&ec->watchdog, e20_watchdog);
	INIT_DELAYED_WORK(&ec->keyboard_work, e20_keyboard_work);
	dev_set_drvdata(&dev->dev, ec);

	ret = e20_read(ec, 0x0740, &project);
	if (ret)
		return dev_err_probe(&dev->dev, ret, "WMI read not confirmed\n");
	if ((project & 0xff) != E20_PROJECT)
		return dev_err_probe(&dev->dev, -ENODEV, "Unexpected project ID\n");
	hwmon = devm_hwmon_device_register_with_info(&dev->dev, "xmge20", ec,
						    &e20_chip, NULL);
	if (IS_ERR(hwmon))
		return PTR_ERR(hwmon);
	ec->keepawake = e20_controls && keyboard_keepawake;
	ret = devm_device_add_group(&dev->dev, &e20_group);
	if (!ret && ec->keepawake)
		mod_delayed_work(system_dfl_wq, &ec->keyboard_work, 120 * HZ);
	return ret;
}

static const struct wmi_device_id e20_ids[] = {
	{ E20_GUID, NULL }, {}
};
static struct wmi_driver e20_driver = {
	.driver = {
		.name = "xmg-e20",
		.suppress_bind_attrs = true,
		.pm = pm_sleep_ptr(&e20_pm),
	},
	.id_table = e20_ids,
	.no_singleton = true,
	.probe = e20_probe,
	.remove = e20_stop,
	.shutdown = e20_stop,
};
module_wmi_driver(e20_driver);

MODULE_LICENSE("GPL");
MODULE_VERSION("0.4.0");
MODULE_DESCRIPTION("XMG NEO E20 sensors, RGB bar, profiles and timed fan controls");
