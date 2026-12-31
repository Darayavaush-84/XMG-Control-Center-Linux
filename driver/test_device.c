// SPDX-License-Identifier: GPL-2.0-only
/* Exercise production callbacks and their shared state in a single process.
 * Linux services, time and the WMI wire are fakes. This is not a kernel
 * scheduler, a physical EC or a substitute for suspend on real hardware. */
#include <assert.h>
#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stddef.h>
#include <string.h>
#include <sys/types.h>

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef unsigned long long u64;
static u64 ticks_ns;
#define ktime_get_ns() (ticks_ns)
typedef unsigned short umode_t;
#define BIT(n) (1U << (n))
#define ARRAY_SIZE(x) (sizeof(x) / sizeof((x)[0]))
#define DIV_ROUND_UP(x, d) (((x) + (d) - 1) / (d))
#define min_t(t, a, b) ((t)(a) < (t)(b) ? (t)(a) : (t)(b))
#define swab16(x) __builtin_bswap16(x)
#define HZ 100UL
static unsigned long jiffies;
#define time_before(x, y) ((long)((x) - (y)) < 0)
#define time_after_eq(x, y) (!time_before(x,y))
#define ktime_get_boottime_seconds() (jiffies / HZ)
#define container_of(p, t, member) ((t *)((char *)(p) - offsetof(t, member)))
#define dev_get_drvdata(dev) ((dev)->data)
#define dev_err(...) ((void)0)
#define dev_err_ratelimited(...) ((void)0)
#define dev_warn(...) ((void)0)

struct mutex { bool locked; };
static struct mutex *held;
static void mutex_lock(struct mutex *lock)
{
	assert(!held && !lock->locked);
	held = lock;
	ticks_ns += 100;
	lock->locked = true;
}
static void mutex_unlock(struct mutex *lock)
{
	assert(held == lock && lock->locked);
	held = NULL;
	lock->locked = false;
}

struct work_struct { int id; };
struct delayed_work { struct work_struct work; bool pending; unsigned long delay; };
#define to_delayed_work(p) container_of(p, struct delayed_work, work)
#define mod_delayed_work(q, w, d) do { (w)->pending = true; (w)->delay = (d); } while (0)
#define cancel_delayed_work(w) ((w)->pending = false)
#define cancel_delayed_work_sync(w) do { assert(!held); cancel_delayed_work(w); } while (0)

struct device { void *data; };
struct wmi_device { struct device dev; };
struct dev_pm_ops { int (*suspend)(struct device *); int (*resume)(struct device *); };
#define DEFINE_SIMPLE_DEV_PM_OPS(n, s, r) const struct dev_pm_ops n = {s, r}
struct device_attribute {
	ssize_t (*show)(struct device *, struct device_attribute *, char *);
	ssize_t (*store)(struct device *, struct device_attribute *, const char *, size_t);
};
#define DEVICE_ATTR_RO(n) struct device_attribute dev_attr_##n = {n##_show, NULL}
#define DEVICE_ATTR_ADMIN_RO DEVICE_ATTR_RO
#define DEVICE_ATTR_RW(n) struct device_attribute dev_attr_##n = {n##_show, n##_store}
#define DEVICE_ATTR_WO(n) struct device_attribute dev_attr_##n = {NULL, n##_store}
#define sysfs_emit(buf, ...) snprintf(buf, 4096, __VA_ARGS__)
#define sysfs_emit_at(buf, at, ...) snprintf((buf)+(at),4096-(at),__VA_ARGS__)
static bool sysfs_streq(const char *s, const char *target)
{
	size_t n = strlen(target);
	return !strncmp(s, target, n) && (!s[n] || !strcmp(s+n, "\n"));
}
static int hex2bin(u8 *out, const char *s, size_t size)
{
	const char *digits = "0123456789abcdef";
	size_t i;
	for (i = 0; i < size; i++) {
		const char *a = strchr(digits, s[2*i]);
		const char *b = strchr(digits, s[2*i+1]);
		if (!a || !b)
			return -1;
		out[i] = (u8)((a-digits)*16 + (b-digits));
	}
	return 0;
}

static bool admin, ac, power_error;
#define capable(request) (admin)
struct power_supply { int tag; };
union power_supply_propval { int intval; };
static struct power_supply mock_supply;
#define power_supply_get_by_name(name) (&mock_supply)
#define power_supply_get_property(s, p, v) ((v)->intval = ac, power_error ? -EIO : 0)
#define power_supply_put(s) ((void)(s))
#define IS_ERR_OR_NULL(s) (!(s))
enum hwmon_sensor_types { hwmon_fan, hwmon_temp };
enum { hwmon_fan_input, hwmon_fan_label, hwmon_temp_input, hwmon_temp_label };
struct hwmon_ops {
	umode_t (*is_visible)(const void *, enum hwmon_sensor_types, u32, int);
	int (*read)(struct device *, enum hwmon_sensor_types, u32, int, long *);
	int (*read_string)(struct device *, enum hwmon_sensor_types, u32, int, const char **);
};
struct hwmon_channel_info { int type; };
#define HWMON_CHANNEL_INFO(t, ...) (&(const struct hwmon_channel_info){hwmon_##t})
struct hwmon_chip_info {
	const struct hwmon_ops *ops;
	const struct hwmon_channel_info *const *info;
};

#define __KERNEL__
#include "e20/e20.h"
#define XMG_E20_WMI_TRANSPORT_H
bool e20_controls;
static struct wmi_device wdev;
static struct e20 ec;
static u8 bank[0xa00];
static int reads, writes, fail_at;
static bool stuck, lose_reply;
static int unplug_read, forward_on_battery;
static bool gpu_recovers, gpu_fails;
static int e20_wire_read(struct e20 *dev, u16 reg, u16 *pair)
{
	assert(dev == &ec && dev->lock.locked && (size_t)reg + 1 < sizeof(bank));
	reads++;
	ticks_ns += 200;
	if (reads == unplug_read)
		ac = false;
	if (stuck || reads == fail_at)
		return -EIO;
	*pair = bank[reg] | ((u16)bank[reg+1] << 8);
	if (reg == 0x044f && (gpu_recovers || gpu_fails)) {
		bank[0x069d] = gpu_recovers ? 0 : 10;
		bank[0x044f] = gpu_recovers ? 71 : 32;
	}
	return 0;
}
static int e20_wire_invoke(struct e20 *dev, u8 *request, u8 *answer)
{
	u16 reg = request[0] | ((u16)request[1] << 8);
	assert(dev == &ec && dev->lock.locked && !stuck);
	assert(reg == E20_AP_REG || reg == 0x08a5 || reg == E20_CONTROL ||
	       (reg >= E20_CURVE_BASE && reg <= E20_LIGHTBAR+3));
	assert(request[3] == bank[reg+1]);
	if (reg >= E20_CURVE_BASE && reg < E20_LIGHTBAR)
		assert(!(bank[E20_AP_REG] & E20_AP));
	if (reg == E20_CONTROL)
		assert(!(request[2] & E20_BOOST));
	if (!ac && reg >= E20_LIGHTBAR && reg <= E20_LIGHTBAR + 3 &&
	    request[2] != (reg == E20_LIGHTBAR ? 0x89 : 0))
		forward_on_battery++;
	writes++;
	ticks_ns += 500;
	bank[reg] = request[2];
	memcpy(answer, request, E20_LEN);
	return lose_reply ? -EIO : 0;
}

#include "e20/transport.c"
#include "e20/profiles.c"
#include "e20/keyboard.c"
#include "e20/diagnostics.c"
#include "e20/fans.c"
#include "e20/lightbar.c"
#include "e20/sensors.c"
#include "e20/power.c"

static void init(void)
{
	assert(!held);
	ec = (struct e20){ .wdev = &wdev, .keepawake = true };
	wdev.dev.data = &ec;
	jiffies = HZ;
	ac = admin = e20_controls = true;
	stuck = lose_reply = false;
	unplug_read = forward_on_battery = 0;
	gpu_recovers = gpu_fails = false;
	reads = writes = fail_at = 0;
	memset(bank, 0, sizeof(bank));
	bank[0x740] = 15;
	bank[0x741] = 0x80;
	bank[0x748] = 0x89;
	bank[0x765] = 0xc0;
	bank[0x751] = 0xa0;
	bank[0x752] = 0x6c;
	bank[0x490] = 7;
	bank[0x46a] = 35;
	bank[0x46b] = 60;
	bank[0x8e6] = 0x5b;
	bank[0x8e7] = 0x9f;
	bank[0x8e8] = 2;
	bank[0x43e] = 55;
	bank[0x44f] = 38;
	bank[0x06e6] = 1;
	bank[0x464] = 8;
	bank[0x46c] = 10;
}
static void expect(struct device_attribute *attr, const char *expected)
{
	char buf[4096];
	ssize_t len = attr->show(&wdev.dev, attr, buf);
	assert(len == (ssize_t)strlen(expected));
	assert(!strcmp(buf, expected));
}
static int send(struct device_attribute *attr, const char *value)
{
	ssize_t len = (ssize_t)strlen(value);
	ssize_t ret = attr->store(&wdev.dev, attr, value, len);
	assert(ret < 0 || ret == len);
	return ret < 0 ? (int)ret : 0;
}
#define SHOW(key, expected) expect(&dev_attr_xmg_##key, expected)
#define STORE(key, value) send(&dev_attr_xmg_##key, value)

/* Lose AC on every possible read, including the last read before dispatch.
 * The old values in init() differ from every new byte in this command. */
static void bar_unplug(void)
{
	int i, count, unsafe = 0;
	u8 old[4];

	init();
	memcpy(old, bank + E20_LIGHTBAR, sizeof(old));
	assert(!STORE(bar_style, "rgb:241801") && writes == 4);
	count = reads;
	for (i = 1; i <= count; i++) {
		init();
		unplug_read = i;
		assert(STORE(bar_style, "rgb:241801") < 0 && !ac);
		assert(!memcmp(old, bank + E20_LIGHTBAR, sizeof(old)));
		unsafe += forward_on_battery;
	}
	printf("RGB: %d forward writes on battery in %d disconnect positions\n", unsafe, count);
	assert(!unsafe);
}

static void gpu_transition(void)
{
	int recover;

	for (recover = 0; recover < 2; recover++) {
		init();
		assert(!STORE(curve, "trial:2328323c41"));
		gpu_recovers = recover;
		gpu_fails = !recover;
		if (recover) {
			bank[0x044f] = 32;
			bank[0x069d] = 10;
		}
		e20_watchdog(&ec.watchdog.work);
		assert(!ec.trial.pending && !(bank[E20_AP_REG] & E20_AP));
		SHOW(curve_event, "v1 sensor 1 1 0\n");
	}
}

static void statistics(void)
{
	char buf[4096];
	long rpm;
	int n;

	init();
	SHOW(stats, "v1 reads=0 writes=0 errors=0 wire_ns=0 wire_peak_ns=0"
	     " locks=0 wait_ns=0 wait_peak_ns=0 retries=0 recoveries=0\n");
	SHOW(status, "balanced auto rw\n");
	stuck = true;
	assert(xmg_status_show(&wdev.dev, NULL, buf) == -EIO);
	SHOW(stats, "v1 reads=2 writes=0 errors=1 wire_ns=400 wire_peak_ns=200"
	     " locks=2 wait_ns=200 wait_peak_ns=100 retries=0 recoveries=0\n");
	assert(reads == 2 && !writes);
	stuck = false;
	lose_reply = true;
	assert(STORE(command, "balanced:enthusiast") == -EIO);
	assert(ec.stats.errors == 2 && ec.stats.writes == 1 && writes == 1);
	assert(ec.stats.wire.peak_ns == 500 && ec.stats.wire.total_ns == reads * 200ULL + 500);
	init();
	assert(!STORE(curve, "trial:2328323c41"));
	jiffies = ec.trial.deadline;
	n = reads;
	assert(xmg_monitor_show(&wdev.dev, NULL, buf) == -EBUSY);
	assert(xmg_status_show(&wdev.dev, NULL, buf) == -EBUSY);
	assert(e20_ops.read(&wdev.dev, hwmon_fan, hwmon_fan_input, 0, &rpm) == -EBUSY);
	assert(n == reads && !ec.stats.errors);
	e20_watchdog(&ec.watchdog.work);
	assert(!ec.trial.pending && !ec.stats.retries && !ec.stats.recoveries);
}

static void diagnostics(void)
{
	char buf[4096];

	init();
	SHOW(telemetry,
	     "v1 mode=a0 ac=1 flags=00 pl1=35 pl2=60 family=5b9f variant=2"
	     " cpu=55 gpu=38 cpu_step=0 gpu_step=0 cpu_request=0 gpu_request=0"
	     " target=0 spinup=0 cooldown=0 rpm1=2048 rpm2=2560 startup=0 power_wait=0"
	     " gpu_misses=0 gpu_skip=0 cpu_code=00 gpu_code=00 limit_code=00 cap1=0 cap2=0\n");
	assert(reads == 27);
	assert(xmg_telemetry_show(&wdev.dev,NULL,buf) == -EAGAIN && reads == 27);
	SHOW(curve_check,"ready\n");
	assert(xmg_curve_check_show(&wdev.dev,NULL,buf) == -EAGAIN);
	jiffies += 3*HZ;
	bank[0x43e] = 75;
	SHOW(curve_check,"warm\n");
	assert(!writes);
}

static void profiles(void)
{
	long val;
	int n;
	init();
	SHOW(monitor, "v1|balanced auto rw|2048 2560|idle|v1 none\n");
	assert(reads == 4);
	assert(!e20_ops.read(&wdev.dev, hwmon_fan, hwmon_fan_input, 1, &val));
	assert(val == 2560 && reads == 4);
	assert(!e20_ops.read(&wdev.dev, hwmon_temp, hwmon_temp_input, 1, &val));
	assert(val == 38000 && reads == 9);
	assert(e20_ops.is_visible(NULL, hwmon_temp, hwmon_temp_input, 0) == 0444);
	assert(!e20_ops.is_visible(NULL, hwmon_temp, hwmon_temp_input, 2));
	assert(STORE(command,"balanced") == -EINVAL);
	assert(STORE(command,"boost") == -EINVAL);
	assert(STORE(command,"auto") == -EINVAL);
	admin = false;
	assert(STORE(command,"balanced:enthusiast") == -EPERM);
	assert(STORE(keyboard_hint,"dark") == -EPERM);
	assert(STORE(curve,"trial:2328323c41") == -EPERM);
	admin = true;
	e20_controls = false;
	assert(STORE(command,"balanced:enthusiast") == -EPERM);
	assert(STORE(keyboard_keepawake,"on") == -EPERM);
	e20_controls = true;
	assert(!writes);
	/* A cached frame cannot authorize a command or mask a key. */
	bank[E20_CONTROL] = E20_OVERBOOST;
	SHOW(status, "overboost auto rw\n");
	assert(!ec.cache.fans_valid);
	SHOW(monitor, "v1|overboost auto rw|2048 2560|idle|v1 none\n");
	assert(STORE(command,"balanced:enthusiast") == -EAGAIN && !writes);
	assert(!STORE(command,"overboost:balanced\n") && writes == 1);
	assert(!ec.cache.fans_valid && !ec.cache.temp_valid[1]);
	SHOW(monitor, "v1|balanced auto rw|2048 2560|idle|v1 none\n");
	lose_reply = true;
	assert(STORE(command,"balanced:enthusiast") == -EIO);
	assert(writes == 2 && !ec.cache.fans_valid);
	SHOW(status,"enthusiast auto rw\n");
	bank[E20_CONTROL] |= E20_BOOST;
	SHOW(status,"enthusiast external rw\n");
	assert(STORE(command,"enthusiast:balanced") == -EBUSY);
	assert(writes == 2);
	n = reads;
	assert(STORE(command,"balanced:boost") == -EINVAL && reads == n);
}

static void keyboard(void)
{
	int i;
	init();
	for (i = 0; i < 40; i++)
		e20_keyboard_work(&ec.keyboard_work.work);
	assert(reads == 40 && !writes);
	assert(!STORE(keyboard_hint,"dark"));
	SHOW(keyboard_hint,"dark\n");
	SHOW(keyboard_keepawake,"on\n");
	assert(!ec.keyboard_work.pending);
	e20_keyboard_work(&ec.keyboard_work.work);
	assert(!ec.keyboard_work.pending && reads == 40 && !writes);
	assert(!STORE(keyboard_hint,"normal"));
	assert(ec.keyboard_work.pending && ec.keyboard_work.delay == 5 * HZ);
	stuck = true;
	e20_keyboard_work(&ec.keyboard_work.work);
	assert(ec.keyboard_work.delay == 5 * HZ && ec.keyboard_failures == 1);
	e20_keyboard_work(&ec.keyboard_work.work);
	assert(ec.keyboard_work.delay == 15 * HZ && ec.keyboard_failures == 2);
	e20_keyboard_work(&ec.keyboard_work.work);
	assert(ec.keyboard_work.delay == 120 * HZ && ec.keyboard_failures == 2);
	stuck = false;
	bank[0x8a5] = 1;
	bank[0x8a6] = 96;
	e20_keyboard_work(&ec.keyboard_work.work);
	assert(!ec.keyboard_failures && writes == 1 && !bank[0x8a5] && bank[0x8a6] == 96);
	bank[0x8a5] = 1;
	lose_reply = true;
	e20_keyboard_work(&ec.keyboard_work.work);
	SHOW(keyboard_keepawake,"error\n");
	assert(STORE(keyboard_hint,"normal") == -EBUSY);
	for (i = 0; i < 100; i++)
		e20_keyboard_work(&ec.keyboard_work.work);
	assert(writes == 2 && !ec.keepawake);
	assert(!STORE(keyboard_keepawake,"off"));
	assert(STORE(keyboard_hint,"normal") == -EBUSY);
	SHOW(keyboard_keepawake,"off\n");
}

static void lifecycle(void)
{
	char buf[4096];
	long val;
	int n;
	u8 original[sizeof(bank)];
	init();
	memcpy(original,bank,sizeof(bank));
	assert(!STORE(keyboard_hint,"dark"));
	assert(!STORE(curve,"trial:2328323c41"));
	assert(ec.watchdog.pending && (bank[E20_AP_REG] & E20_AP));
	SHOW(monitor,"v1|balanced curve rw|2048 2560|active 30 35 40 50 60 65|v1 none\n");
	assert(STORE(command,"balanced:enthusiast") == -EBUSY);
	n = reads;
	assert(e20_ops.read(&wdev.dev, hwmon_temp, hwmon_temp_input, 0, &val) == -EBUSY);
	assert(xmg_indicators_show(&wdev.dev,NULL,buf) == -EBUSY);
	assert(xmg_lightbar_show(&wdev.dev,NULL,buf) == -EBUSY);
	assert(xmg_telemetry_show(&wdev.dev,NULL,buf) == -EBUSY);
	assert(xmg_battery_info_show(&wdev.dev,NULL,buf) == -EBUSY);
	assert(reads == n);
	stuck = true;
	assert(e20_pm.suspend(&wdev.dev) == -EIO);
	assert(!ec.blocked && ec.trial.pending && ec.watchdog.pending);
	SHOW(curve,"recovering\n");
	SHOW(curve_event,"v1 suspend 1 1 1\n");
	jiffies += 2*HZ;
	n = reads;
	assert(xmg_monitor_show(&wdev.dev,NULL,buf) == -EBUSY);
	assert(reads == n);
	SHOW(curve,"recovering\n");
	assert(!ec.cache.fans_valid);
	stuck = false;
	e20_watchdog(&ec.watchdog.work);
	SHOW(curve_event,"v1 suspend 1 2 0\n");
	SHOW(curve,"idle\n");
	assert(!memcmp(original, bank, sizeof(bank)));
	SHOW(monitor,"v1|balanced auto rw|2048 2560|idle|v1 suspend 1 2 0\n");
	assert(!e20_pm.suspend(&wdev.dev));
	assert(ec.blocked && !ec.cache.fans_valid && !ec.watchdog.pending && !ec.keyboard_work.pending);
	n = reads;
	assert(STORE(curve,"trial:2328323c41") == -EBUSY);
	assert(STORE(command,"balanced:enthusiast") == -EBUSY);
	assert(STORE(keyboard_hint,"normal") == -EBUSY);
	assert(xmg_monitor_show(&wdev.dev,NULL,buf) == -EBUSY);
	assert(xmg_status_show(&wdev.dev,NULL,buf) == -EBUSY);
	e20_watchdog(&ec.watchdog.work);
	e20_keyboard_work(&ec.keyboard_work.work);
	assert(reads == n);
	bank[0x464] = 9;
	assert(!e20_pm.resume(&wdev.dev));
	assert(!ec.blocked && !ec.keyboard_dark && ec.keyboard_work.pending);
	assert(ec.keyboard_work.delay == 5*HZ && !ec.cache.fans_valid);
	SHOW(monitor,"v1|balanced auto rw|2304 2560|idle|v1 suspend 1 2 0\n");
	assert(!STORE(curve,"trial:2328323c41"));
	e20_stop(&wdev);
	assert(!ec.trial.pending && ec.blocked && !ec.watchdog.pending && !ec.keyboard_work.pending);
	original[0x464] = 9;
	assert(!memcmp(original, bank, sizeof(bank)));
}

/* Five minutes of virtual time including firmware-owned operation after
 * expiry or a threshold. No extension, repeated trial or clock reset. */
static void five_minutes(bool warm)
{
	int sec, final_writes;
	u8 original[sizeof(bank)];
	init();
	memcpy(original,bank,sizeof(bank));
	assert(!STORE(curve,"trial:2328323c41"));
	final_writes = 0;
	for (sec = 1; sec <= 300; sec++) {
		jiffies += HZ;
		if (warm && sec == 24)
			bank[0x43e] = 75;
		if (ec.watchdog.pending) {
			ec.watchdog.pending = false;
			e20_watchdog(&ec.watchdog.work);
		}
		if (sec < (warm ? 24 : 30)) {
			assert(ec.trial.active && ec.watchdog.pending);
		} else {
			assert(!ec.trial.pending && !ec.watchdog.pending);
			if (!final_writes)
				final_writes = writes;
			assert(writes == final_writes);
			assert(!(bank[E20_AP_REG] & E20_AP));
		}
	}
	SHOW(curve_event, warm ? "v1 cpu 25 1 0\n" : "v1 expired 31 1 0\n");
	bank[0x43e] = 55;
	assert(!memcmp(original, bank, sizeof(bank)));
}

/* Let the real watchdog run, with only the WMI replies missing.
 * An expired request is not proof that the EC dropped application mode. */
static void lost_transport(unsigned int outage, bool battery)
{
	unsigned int i;
	u8 original[sizeof(bank)];
	int writes_before;
	init();
	memcpy(original, bank, sizeof(bank));
	assert(!STORE(curve, "trial:2328323c41"));
	writes_before = writes;
	stuck = true;
	ac = !battery;
	for (i = 1; i <= outage; i++) {
		jiffies += HZ;
		ec.watchdog.pending = false;
		e20_watchdog(&ec.watchdog.work);
		assert(ec.trial.pending && ec.trial.armed && !ec.trial.active);
		assert(ec.watchdog.pending && ec.watchdog.delay == HZ);
		assert(ec.trial.event.attempts == i && ec.trial.event.at == 2);
		assert(!strcmp(ec.trial.event.reason, battery ? "power" : "comm"));
		assert((bank[E20_AP_REG] & E20_AP) && writes == writes_before);
		SHOW(curve, "recovering\n");
		assert(STORE(curve, "trial:2328323c41") == -EBUSY);
	}
	stuck = false;
	jiffies += HZ;
	ec.watchdog.pending = false;
	e20_watchdog(&ec.watchdog.work);
	assert(!ec.watchdog.pending && !ec.trial.pending);
	assert(!memcmp(original, bank, sizeof(bank)));
	assert(ec.trial.event.attempts == outage + 1);
	assert(ec.stats.retries == outage && ec.stats.recoveries == 1);
	SHOW(curve, "idle\n");
}

/* No user-space renewal can provide an independent hardware timeout.
 * A driver teardown cancels the last retry after three failed attempts. */
static void exit_without_transport(void)
{
	init();
	assert(!STORE(curve, "trial:2328323c41"));
	stuck = true;
	e20_stop(&wdev);
	assert(ec.blocked && ec.trial.pending && ec.trial.armed);
	assert(!ec.watchdog.pending && !ec.keyboard_work.pending);
	assert(ec.trial.event.attempts == 3 && !strcmp(ec.trial.event.reason, "exit"));
	assert(bank[E20_AP_REG] & E20_AP);
}

/* Cut power at each whole second of a trial. Test both a tick first
 * and a suspend callback first. Firmware bytes must be restored in full. */
static void power_sweep(void)
{
	int i, sleep_first;
	u8 original[sizeof(bank)];
	for (i = 0; i <= 30; i++) {
		for (sleep_first = 0; sleep_first < 2; sleep_first++) {
			init();
			memcpy(original, bank, sizeof(bank));
			assert(!STORE(curve, "trial:2328323c41"));
			jiffies += i * HZ;
			ac = false;
			if (!sleep_first)
				e20_watchdog(&ec.watchdog.work);
			assert(!e20_pm.suspend(&wdev.dev));
			assert(ec.blocked && !ec.trial.pending && !ec.watchdog.pending);
			assert(!strcmp(ec.trial.event.reason, sleep_first ? "suspend" :
				       (i == 30 ? "expired" : "power")));
			assert(ec.trial.event.attempts == 1);
			assert(!e20_pm.resume(&wdev.dev));
			assert(!ec.blocked && ec.keyboard_work.pending);
			assert(STORE(curve, "trial:2328323c41") == -ENODEV);
			assert(!memcmp(original, bank, sizeof(bank)));
		}
	}
}

int main(void)
{
	statistics();
	gpu_transition();
	bar_unplug();
	diagnostics();
	profiles();
	init();
	assert(STORE(command,"battery:balanced:overboost") < 0 && !writes);
	ac = false;
	bank[0x490] &= ~1;
	bank[0x46a] = bank[0x46b] = 50;
	assert(STORE(command,"balanced:overboost") < 0 && !writes);
	assert(STORE(command,"battery:balanced:boost") < 0 && !writes);
	power_error = true;
	assert(STORE(command,"battery:balanced:overboost") < 0 && !writes);
	power_error = false;
	assert(!STORE(command,"battery:balanced:overboost") && writes == 1);
	assert(bank[E20_CONTROL] == E20_OVERBOOST);
	keyboard();
	lifecycle();
	five_minutes(true);
	five_minutes(false);
	power_sweep();
	lost_transport(300, false);
	lost_transport(900, true);
	exit_without_transport();
	puts("62 power/sleep races, AP still armed during 300/900 s outages and after failed teardown, recovery on transport return OK");
	assert(!held);
	puts("Callbacks: sysfs, hwmon, timer, PM failure/retry, exit, 2 x 300 simulated seconds OK");
	return 0;
}
