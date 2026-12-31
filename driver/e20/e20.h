/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef XMG_E20_E20_H
#define XMG_E20_E20_H

#include <linux/capability.h>
#include <linux/device.h>
#include <linux/dmi.h>
#include <linux/err.h>
#include <linux/hwmon.h>
#include <linux/jiffies.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/pm.h>
#include <linux/power_supply.h>
#include <linux/slab.h>
#include <linux/swab.h>
#include <linux/timekeeping.h>
#include <linux/wmi.h>
#include <linux/workqueue.h>
#include <linux/hex.h>

#define E20_GUID "ABBC0F6F-8EA1-11D1-00A0-C90629100000"
#define E20_PROJECT 0x0f
#define E20_LEN 40
#define E20_LIGHTBAR 0x0748
#define E20_BAR_OFF BIT(2)
#define E20_HAS_BAR BIT(6)
#define E20_CONTROL 0x0751
#define E20_NEIGHBOUR 0x6c
#define E20_BALANCED 0xa0
#define E20_BOOT_BALANCED 0xb0
#define E20_ENTHUSIAST 0x20
#define E20_OVERBOOST 0x30
#define E20_BOOST BIT(6)

struct e20;
int e20_read(struct e20 *ec, u16 reg, u16 *pair);
int e20_invoke(struct e20 *ec, u8 *request, u8 *answer);
bool e20_ac(void);
bool e20_on_battery(void);

#include "controls.h"
#include "sample.h"

struct e20_timing {
	u64 count, total_ns, peak_ns;
};

struct e20_stats {
	struct e20_timing wire, wait;
	u64 writes, errors, retries, recoveries;
};

struct e20 {
	struct mutex lock;
	struct e20_stats stats;
	struct wmi_device *wdev;
	struct delayed_work watchdog;
	struct delayed_work keyboard_work;
	bool keepawake;
	bool keyboard_error;
	bool keyboard_dark;
	unsigned int keyboard_failures;
	struct e20_cache cache;
	struct e20_trial trial;
	unsigned long last_diagnostic;
	unsigned long last_pack;
	unsigned long last_preflight;
	bool blocked;
};

static inline void e20_elapsed(struct e20_timing *t, u64 start)
{
	u64 elapsed = ktime_get_ns() - start;

	t->count++;
	t->total_ns += elapsed;
	if (elapsed > t->peak_ns)
		t->peak_ns = elapsed;
}

static inline void e20_lock(struct e20 *ec)
{
	u64 start = ktime_get_ns();

	mutex_lock(&ec->lock);
	e20_elapsed(&ec->stats.wait, start);
}

/* Do not start new display transactions ahead of a due release. */
static inline bool e20_release_due(const struct e20 *ec)
{
	return ec->trial.pending && (!ec->trial.active ||
				     time_after_eq(jiffies, ec->trial.deadline));
}

extern bool e20_controls;
extern const struct hwmon_chip_info e20_chip;
extern const struct dev_pm_ops e20_pm;
int e20_emit_trial(const struct e20_trial *t, char *buf, int at);
int e20_emit_event(const struct e20_trial *t, char *buf, int at);
void e20_watchdog(struct work_struct *work);
void e20_schedule(struct e20 *ec);
int e20_end_trial(struct e20 *ec, const char *reason);
void e20_keyboard_work(struct work_struct *work);
void e20_stop(struct wmi_device *dev);

extern struct device_attribute dev_attr_xmg_status;
extern struct device_attribute dev_attr_xmg_stats;
extern struct device_attribute dev_attr_xmg_monitor;
extern struct device_attribute dev_attr_xmg_keyboard_hint;
extern struct device_attribute dev_attr_xmg_lightbar;
extern struct device_attribute dev_attr_xmg_command;
extern struct device_attribute dev_attr_xmg_indicators;
extern struct device_attribute dev_attr_xmg_keyboard_idle;
extern struct device_attribute dev_attr_xmg_keyboard_keepawake;
extern struct device_attribute dev_attr_xmg_telemetry;
extern struct device_attribute dev_attr_xmg_battery_info;
extern struct device_attribute dev_attr_xmg_lightbar_info;
extern struct device_attribute dev_attr_xmg_curve;
extern struct device_attribute dev_attr_xmg_curve_event;
extern struct device_attribute dev_attr_xmg_curve_check;
extern struct device_attribute dev_attr_xmg_bar_style;
extern struct device_attribute dev_attr_xmg_bar_details;

/* Restrict each store to a fixed-size, canonical record, with optional LF. */
static inline bool e20_decode(const char *buf, size_t count, const char *prefix,
		       u8 *bytes, size_t size)
{
	size_t n = strlen(prefix);

	if (count && buf[count - 1] == '\n')
		count--;
	return count == n + 2 * size && !memcmp(buf, prefix, n) &&
	       !hex2bin(bytes, buf + n, size);
}

static inline const char *e20_fan_mode(const struct e20 *ec, u8 mode)
{
	if (ec->trial.pending)
		return "curve";
	return mode & E20_BOOST ? "external" : "auto";
}

#endif
