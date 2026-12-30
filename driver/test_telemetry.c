/* SPDX-License-Identifier: GPL-2.0-only */
/* Exercise the module's actual collector on a read-only synthetic EC. */
#include <assert.h>
#include <stdbool.h>
#include <errno.h>
#include <string.h>
#include <stdint.h>
#include <stddef.h>

typedef uint8_t u8;
typedef uint16_t u16;
#define HZ 1000UL
#define E20_CONTROL 0x0751
#define E20_NEIGHBOUR 0x6c
#define E20_PROJECT 0xf
#define E20_BOOST 0x40
#define E20_BAR_OFF 4
#define swab16(v) __builtin_bswap16(v)
#define time_before(a, b) ((long)((a) - (b)) < 0)
#define time_after_eq(a, b) (!time_before(a, b))
static unsigned long jiffies;
struct e20 {
	bool blocked;
	struct { bool pending; } trial;
	unsigned long last_diagnostic, last_pack;
	bool battery;
	unsigned int reads, delay, fail_at;
	u16 reg[0x1000];
	u16 change;
};

static const char *e20_name(u8 v)
{
	return v == 0xa0 || v == 0xb0 || v == 0x20 || v == 0x30 ? "mode" : NULL;
}

static int e20_read(struct e20 *ec, u16 address, u16 *value)
{
	static const u16 expected[] = {
		0x740, 0x751, 0x490, 0x46a, 0x8e6, 0x8e8, 0x43e, 0x45b, 0x44f, 0x69d,
		0x460, 0x468, 0x670, 0x672, 0x986, 0x464, 0x46c, 0x9ee,
		0x80f, 0x620, 0x626, 0x874, 0x87c, 0x46a, 0x490, 0x751, 0x740,
	};
	static const u16 pack[] = {
		0x740, 0x490, 0x402, 0x404, 0x4a6, 0x404, 0x402, 0x490, 0x740,
	};
	if (ec->battery) {
		assert(ec->reads < sizeof(pack)/sizeof(*pack));
		assert(pack[ec->reads] == address);
	} else {
		assert(ec->reads < sizeof(expected)/sizeof(*expected));
		assert(expected[ec->reads] == address);
	}
	jiffies += ec->delay;
	if (++ec->reads == ec->fail_at)
		return -EIO;
	*value = ec->reg[address];
	if (ec->reads > (ec->battery ? 5U : 23U) && address == ec->change)
		*value ^= 1;
	return 0;
}

#include "e20/telemetry.h"
#include "e20/bar_effect.h"

static struct e20 example(void)
{
	struct e20 e = { .delay = 50 };
	e.reg[0x740] = 15;
	e.reg[0x751] = 0x6cb0;
	e.reg[0x490] = 0x05;
	e.reg[0x46a] = 0x3c23;
	e.reg[0x8e6] = 0x9f5b;
	e.reg[0x8e8] = 0xee02;
	e.reg[0x43e] = 0x1135;
	e.reg[0x44f] = 0xab23;
	e.reg[0x460] = 0x3c01;
	e.reg[0x670] = 0x003c;
	e.reg[0x986] = 180;
	e.reg[0x464] = 0x1508;
	return e;
}

static void battery(void)
{
	struct e20 e = example();
	struct e20_pack s = {0};
	unsigned int i;
	u16 changed[] = { 0x740, 0x490, 0x402, 0x404 };

	e.battery = true;
	e.reg[0x490] = 7;
	e.reg[0x402] = 6000;
	e.reg[0x404] = 5400;
	e.reg[0x4a6] = 42;
	for (i = 1; i <= 9; i++) {
		struct e20 test = e;
		test.fail_at = i;
		assert(e20_collect_battery(&test, &s) == -EIO && test.reads == i);
	}
	for (i = 0; i < 4; i++) {
		struct e20 test = e;
		test.change = changed[i];
		assert(e20_collect_battery(&test, &s) == -EAGAIN);
	}
	assert(!e20_collect_battery(&e, &s) && e.reads == 9);
	assert(s.design == 6000 && s.full == 5400 && s.counter == 42);
	assert(e20_collect_battery(&e, &s) == -EAGAIN);
	jiffies += 3000;
	e.reads = 0;
	e.reg[0x490] = 3;
	assert(e20_collect_battery(&e, &s) == -ENODATA && e.reads == 2);
	jiffies += 3000;
	e.reads = 0;
	e.reg[0x490] = 6;
	e.reg[0x404] = 0xffff;
	assert(e20_collect_battery(&e, &s) == -ENODATA);
	e.trial.pending = true;
	assert(e20_collect_battery(&e, &s) == -EBUSY);
}

int main(void)
{
	struct e20 e = example();
	struct e20_sample s = {0};
	unsigned int i;
	u16 changed[] = { 0x740, 0x751, 0x490, 0x46a };

	assert(!strcmp(e20_bar_effect(0x89), "sequence"));
	assert(!strcmp(e20_bar_effect(0x8d), "off"));
	assert(!strcmp(e20_bar_effect(0x09), "fixed"));
	assert(!strcmp(e20_bar_effect(0x0b), "conditional"));
	battery();
	jiffies = 100;
	assert(!e20_collect(&e, &s));
	assert(e.reads == 27 && jiffies == 1450);
	assert(s.mode == 0xb0 && s.pl1 == 35 && s.pl2 == 60 && s.ac == 1);
	assert(s.family == 0x5b9f && s.variant == 2 && s.cpu == 53 && s.gpu == 35);
	assert(s.cpu_step == 1 && s.cpu_request == 60 && !s.gpu_step && !s.gpu_request);
	assert(s.target == 60 && s.cooldown == 180 && !s.spinup);
	assert(s.rpm1 == 2069 && s.rpm2 == 0);
	assert(s.gpu_misses == 0 && s.gpu_skip == 0);
	assert(!s.cpu_code && !s.gpu_code && !s.limit_code && !s.cap1 && !s.cap2);
	assert(e20_collect(&e, &s) == -EAGAIN && e.reads == 27);
	e.reads = 0;
	jiffies = 3100;
	e.reg[0x46a] = 0;
	e.reg[0x9ee] = 4;
	e.reg[0x80f] = 40;
	e.reg[0x69d] = 0xbc0a;
	e.reg[0x45b] = 0xab18;
	e.reg[0x620] = 0x5507;
	e.reg[0x626] = 0x5501;
	e.reg[0x874] = 0xaa0a;
	e.reg[0x87c] = 0x550a;
	e.reg[0x44f] = 0x0020;
	assert(!e20_collect(&e, &s));
	assert(s.mode == 0xb0 && !s.pl1 && !s.pl2 && s.startup == 4 && s.power_wait == 40);
	assert(s.gpu_misses == 10 && s.gpu_skip == 1 && s.gpu == 32);
	assert(s.cpu_code == 7 && s.gpu_code == 1 && s.limit_code == 0xab);
	assert(s.cap1 == 10 && s.cap2 == 10);
	for (i = 1; i <= 27; i++) {
		e = example();
		e.fail_at = i;
		s.mode = 0xff;
		assert(e20_collect(&e, &s) == -EIO && e.reads == i && s.mode == 0xff);
		assert(e20_collect(&e, &s) == -EAGAIN && e.reads == i);
	}
	for (i = 0; i < 4; i++) {
		e = example();
		e.change = changed[i];
		assert(e20_collect(&e, &s) == -EAGAIN);
	}
	e = example();
	e.blocked = true;
	assert(e20_collect(&e, &s) == -EBUSY && !e.reads);
	e.blocked = false;
	e.trial.pending = true;
	assert(e20_collect(&e, &s) == -EBUSY && !e.reads);
	e = example();
	e.reg[0x740] = 0xff;
	assert(e20_collect(&e, &s) == -ENODEV && e.reads == 1);
	e = example();
	e.reg[0x751] = 0x6c60;
	assert(e20_collect(&e, &s) == -EBUSY && e.reads == 2);
	e = example();
	e.reg[0x751] = 0x6b20;
	assert(e20_collect(&e, &s) == -EPROTO);
	e = example();
	e.reg[0x751] = 0x6c88;
	assert(e20_collect(&e, &s) == -EPROTO);
	e = example();
	e.reg[0x46c] = swab16(12001);
	assert(e20_collect(&e, &s) == -ERANGE);
	e = example();
	e.delay = 500;
	assert(e20_collect(&e, &s) == -ETIMEDOUT && e.reads == 4);
	e = example();
	e.reg[0x740] = 0xff0f;
	e.reg[0x490] = 0;
	assert(!e20_collect(&e, &s) && s.flags == 0x21 && !s.ac);
	return 0;
}
