// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

static int e20_suspend(struct device *dev)
{
	struct e20 *ec = dev_get_drvdata(dev);
	int ret;

	e20_lock(ec);
	ret = e20_end_trial(ec, "suspend");
	if (ret)
		e20_schedule(ec);
	if (!ret) {
		e20_invalidate(&ec->cache);
		ec->blocked = true;
	}
	mutex_unlock(&ec->lock);
	if (!ret) {
		cancel_delayed_work_sync(&ec->watchdog);
		cancel_delayed_work_sync(&ec->keyboard_work);
	}
	return ret;
}

static int e20_resume(struct device *dev)
{
	struct e20 *ec = dev_get_drvdata(dev);

	e20_lock(ec);
	e20_invalidate(&ec->cache);
	ec->keyboard_failures = 0;
	ec->keyboard_dark = false;
	ec->last_diagnostic = 0;
	ec->last_pack = 0;
	ec->last_preflight = 0;
	ec->blocked = false;
	if (ec->keepawake)
		mod_delayed_work(system_dfl_wq, &ec->keyboard_work, 5 * HZ);
	mutex_unlock(&ec->lock);
	return 0;
}
DEFINE_SIMPLE_DEV_PM_OPS(e20_pm, e20_suspend, e20_resume);

void e20_stop(struct wmi_device *dev)
{
	struct e20 *ec = dev_get_drvdata(&dev->dev);
	int i;

	e20_lock(ec);
	for (i = 0; i < 3 && ec->trial.pending; i++)
		e20_end_trial(ec, "exit");
	if (ec->trial.pending)
		dev_err(&dev->dev, "Curve rollback not confirmed on exit\n");
	ec->blocked = true;
	mutex_unlock(&ec->lock);
	cancel_delayed_work_sync(&ec->watchdog);
	cancel_delayed_work_sync(&ec->keyboard_work);
}
