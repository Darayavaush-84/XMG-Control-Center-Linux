/* SPDX-License-Identifier: GPL-2.0-only */
/* Exercise the production curve watchdog and rollback in RAM. The WMI
 * callback and its one-byte write assertions are shared with test_controls.
 */
#define main run_controls_tests
#include "test_controls.c"
#undef main

static const u8 enhanced[] = { 35, 40, 50, 60, 65 };

static void check_return(const struct e20 *ec, const struct e20 *original,
			 const struct e20_trial *t)
{
	assert(!t->pending && !t->active && !t->armed);
	assert(ec->reg[E20_AP_REG] == original->reg[E20_AP_REG]);
	assert(!memcmp(ec->reg + E20_CURVE_BASE, original->reg + E20_CURVE_BASE, E20_POINTS));
}

/* Cover the entire byte domain, including EC sentinels. Both a rejected
 * activation and a watchdog exit must protect each boundary independently.
 */
static void thermal_boundaries(void)
{
	int cpu, gpu, admitted = 0;

	for (cpu = 0; cpu < 256; cpu++) {
		for (gpu = 0; gpu < 256; gpu++) {
			struct e20_trial t = { 0 };
			struct e20 ec = base(), original = ec;
			const char *why = NULL;

			if (!cpu || cpu == 255)
				why = "sensor";
			else if (cpu >= 75)
				why = "cpu";
			else if (!gpu || gpu == 255)
				why = "sensor";
			else if (gpu >= 68)
				why = "gpu";
			ec.reg[0x43e] = cpu;
			ec.reg[0x44f] = gpu;
			assert(!e20_curve_start(&ec, &t, enhanced) == !why);
			if (why)
				assert(!ec.writes && !t.pending && !t.event.reason);
			else
				assert(!e20_curve_release(&ec, &t));
			check_return(&ec, &original, &t);
			ec = base();
			assert(!e20_curve_start(&ec, &t, enhanced));
			assert(!t.event.reason && !t.event.attempts);
			ec.reg[0x43e] = cpu;
			ec.reg[0x44f] = gpu;
			assert(!e20_curve_tick(&ec, &t));
			if (why) {
				assert(!strcmp(t.event.reason, why) && t.event.attempts == 1);
			} else {
				assert(t.active && !t.event.reason && !t.event.attempts);
				assert(!e20_curve_release(&ec, &t));
				assert(!strcmp(t.event.reason, "manual"));
				admitted++;
			}
			check_return(&ec, &original, &t);
		}
	}
	assert(admitted == 74 * 67);
	printf("Temperatures: 65536 pairs at start and run, %d admitted at each stage\n", admitted);
}

enum disturbance {
	UNPLUG, PROFILE, STALL, READ_IO, READ_NODEV, READ_AGAIN, LOST_REPLY, BAD_ECHO, END_FAULTS
};

static void inject(struct e20 *ec, int op, enum disturbance which)
{
	switch (which) {
	case UNPLUG: ec->unplug_at = op; break;
	case PROFILE: ec->key_at = op; break;
	case STALL: ec->timeout_at = op; break;
	case READ_IO: ec->fail_at = op; break;
	case READ_NODEV: ec->fail_at = op; ec->fail_errno = -ENODEV; break;
	case READ_AGAIN: ec->fail_at = op; ec->fail_errno = -EAGAIN; break;
	case LOST_REPLY: ec->lost_at = op; break;
	case BAD_ECHO: ec->corrupt_at = op; break;
	default: assert(0);
	}
}

/* Match any subset of the existing five entries to the target, since a
 * skipped write changes the operation count and what the driver owns.
 */
static struct e20 configured(int family, int variant, int boot, int mask)
{
	struct e20 ec = base();
	int i;

	ec.reg[0x8e7] = 0x8f + family * 16;
	ec.reg[0x8e8] = variant;
	ec.reg[E20_CONTROL] = boot ? E20_BOOT_BALANCED : E20_BALANCED;
	for (i = 0; i < E20_POINTS; i++)
		ec.reg[E20_CURVE_BASE + i] = ((mask & BIT(i)) ? enhanced[i] : balanced[i]) * 2;
	return ec;
}

static int interrupt_case(int family, int variant, int boot, int mask)
{
	struct e20_trial baseline = { 0 };
	struct e20 original = configured(family, variant, boot, mask);
	struct e20 sample = original;
	int activation, total, op, cases = 0;
	enum disturbance fault;

	assert(!e20_curve_start(&sample, &baseline, enhanced) && baseline.active);
	activation = sample.ops;
	assert(!e20_curve_tick(&sample, &baseline) && baseline.active);
	total = sample.ops;
	assert(!e20_curve_release(&sample, &baseline));
	check_return(&sample, &original, &baseline);
	for (op = 1; op <= total; op++) {
		for (fault = UNPLUG; fault < END_FAULTS; fault++) {
			struct e20_trial t = { 0 };
			struct e20 ec = configured(family, variant, boot, mask);
			int result;

			/* The watchdog does not write until rollback. */
			if (op > activation && fault >= LOST_REPLY)
				continue;
			inject(&ec, op, fault);
			result = e20_curve_start(&ec, &t, enhanced);
			if (op > activation) {
				assert(!result && t.active);
				assert(!e20_curve_tick(&ec, &t) && !t.active);
				if (fault == PROFILE)
					assert(!strcmp(t.event.reason, "profile"));
				else if (fault == UNPLUG)
					assert(!strcmp(t.event.reason, "power"));
				else if (fault == STALL)
					assert(!strcmp(t.event.reason, "timeout"));
				else
					assert(!strcmp(t.event.reason, "comm"));
			} else if (fault < LOST_REPLY) {
				assert(result && !t.active);
			} else if (!result) {
				/* Reply corruption only affects write callbacks. */
				assert(t.active);
				assert(!e20_curve_release(&ec, &t));
			}
			assert(!t.pending);
			if (fault == PROFILE)
				assert(ec.reg[E20_CONTROL] == 0x30);
			check_return(&ec, &original, &t);
			cases++;
		}
	}
	return cases;
}

static int restore_case(int family, int variant, int boot, int mask)
{
	struct e20_trial baseline = { 0 };
	struct e20 original = configured(family, variant, boot, mask);
	struct e20 sample = original;
	int begin, op, late = 0;
	enum disturbance fault;

	assert(!e20_curve_start(&sample, &baseline, enhanced));
	begin = sample.ops;
	assert(!e20_curve_release(&sample, &baseline));
	for (op = begin + 1; op <= sample.ops; op++) {
		for (fault = READ_IO; fault < END_FAULTS; fault++) {
			struct e20_trial t = { 0 };
			struct e20 ec = configured(family, variant, boot, mask);
			unsigned long long at;

			assert(!e20_curve_start(&ec, &t, enhanced));
			ac = false;
			inject(&ec, op, fault);
			at = ktime_get_boottime_seconds();
			if (e20_curve_end(&ec, &t, "suspend")) {
				assert(t.pending && !t.active && t.event.attempts == 1);
				assert(!strcmp(t.event.reason, "suspend"));
				assert(t.event.at == at);
				/* A persistent second fault can block the same
				 * release. It must not erase the first cause. */
				jiffies += 10 * HZ;
				ec.stuck = true;
				assert(e20_curve_release(&ec, &t));
				assert(t.pending && !t.active && t.event.attempts == 2);
				ec.stuck = false;
				assert(!e20_curve_tick(&ec, &t));
				assert(t.event.attempts == 3);
				late++;
			}
			assert(!strcmp(t.event.reason, "suspend"));
			assert(t.event.at == at);
			check_return(&ec, &original, &t);
		}
	}
	return late;
}

static void trial_matrix(void)
{
	int family, variant, boot, mask, cases = 0, late = 0;

	for (family = 0; family < 3; family++)
		for (variant = 1; variant <= 2; variant++)
			for (boot = 0; boot < 2; boot++)
				for (mask = 0; mask < 32; mask++) {
					cases += interrupt_case(family, variant, boot, mask);
					late += restore_case(family, variant, boot, mask);
				}
	printf("Transitions: %d injected positions, %d double-fault rollback recoveries\n", cases, late);
}

static void event_lifecycle(void)
{
	struct e20_trial t = { 0 };
	struct e20 ec = base(), original = ec;
	unsigned long long at;
	unsigned int i;

	jiffies = ULONG_MAX - 1100;
	assert(!e20_curve_start(&ec, &t, enhanced));
	jiffies = t.deadline - 1;
	assert(!e20_curve_tick(&ec, &t));
	assert(!strcmp(t.event.reason, "expired") && t.event.attempts == 1);
	check_return(&ec, &original, &t);
	/* A rejected preflight and redundant release leave the record alone. */
	ac = false;
	assert(e20_curve_start(&ec, &t, enhanced));
	assert(!e20_curve_release(&ec, &t));
	assert(!strcmp(t.event.reason, "expired") && t.event.attempts == 1);
	ac = true;
	assert(!e20_curve_start(&ec, &t, enhanced));
	assert(!t.event.reason && !t.event.attempts);
	ec.reg[E20_CURVE_BASE + 1] = 91;
	assert(!e20_curve_tick(&ec, &t));
	assert(!strcmp(t.event.reason, "table") && !t.pending);
	assert(ec.reg[E20_CURVE_BASE + 1] == 91);
	original.reg[E20_CURVE_BASE + 1] = 91;
	check_return(&ec, &original, &t);
	assert(!e20_curve_start(&ec, &t, enhanced));
	ec.stuck = true;
	assert(e20_curve_tick(&ec, &t));
	at = t.event.at;
	for (i = 2; i < 62; i++) {
		jiffies += HZ;
		assert(e20_curve_end(&ec, &t, "exit"));
		assert(!strcmp(t.event.reason, "comm") && t.event.at == at);
		assert(t.pending && !t.active && t.event.attempts == i);
		assert(ec.reg[E20_AP_REG] & E20_AP);
	}
	t.event.attempts = UINT_MAX;
	ec.stuck = false;
	assert(!e20_curve_release(&ec, &t));
	assert(!strcmp(t.event.reason, "comm") && t.event.at == at);
	assert(t.event.attempts == UINT_MAX);
	check_return(&ec, &original, &t);
	/* A new trial must replace the historical cause. */
	assert(!e20_curve_start(&ec, &t, enhanced));
	ec.reg[0x46a] = 45;
	assert(!e20_curve_tick(&ec, &t));
	assert(!strcmp(t.event.reason, "limits"));
	check_return(&ec, &original, &t);
	puts("Lifecycle: wrap, expiry, concurrent changes and persistent faults OK");
}

static void latency_windows(void)
{
	unsigned int boot, ticks;

	for (boot = 0; boot < 2; boot++) {
		for (ticks = 1; ticks <= 25; ticks++) {
			struct e20 ec = configured(1, 2, boot, 0), original = ec;
			struct e20_trial t = { 0 };
			int ret;

			ec.delay_ticks = ticks;
			ret = e20_curve_start(&ec, &t, enhanced);
			/* The final check and AP write share a two-second
			 * window. B0 also verifies the limits and Q key.
			 */
			if (ticks * (boot ? 25 : 23) < E20_CHECK_TIME) {
				assert(!ret && t.active);
				assert(!e20_curve_release(&ec, &t));
			} else {
				assert(ret == -ETIMEDOUT && !t.active);
			}
			check_return(&ec, &original, &t);
		}
	}
	puts("Latency: 50 A0/B0 timing windows with independent rollback OK");
}

int main(void)
{
	thermal_boundaries();
	trial_matrix();
	event_lifecycle();
	latency_windows();
	return 0;
}
