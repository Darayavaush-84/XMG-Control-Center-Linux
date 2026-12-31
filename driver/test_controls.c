/* SPDX-License-Identifier: GPL-2.0-only */
/* Exercise the production state machine with a one-byte WKBC transport. */
#include <assert.h>
#include <errno.h>
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef uint8_t u8;
typedef uint16_t u16;
#define BIT(n) (1u << (n))
#define HZ 100UL
#define ARRAY_SIZE(x) (sizeof(x) / sizeof((x)[0]))
#define time_before(x, y) ((long)((x) - (y)) < 0)
#define time_after_eq(x, y) (!time_before(x, y))
#define swab16(x) __builtin_bswap16(x)
#define E20_LEN 40
#define E20_PROJECT 15
#define E20_CONTROL 0x751
#define E20_NEIGHBOUR 0x6c
#define E20_BALANCED 0xa0
#define E20_BOOT_BALANCED 0xb0
#define E20_ENTHUSIAST 0x20
#define E20_OVERBOOST 0x30
#define E20_BOOST BIT(6)
#define E20_LIGHTBAR 0x748
#define E20_BAR_OFF BIT(2)
static unsigned long jiffies;
static unsigned long long ktime_get_boottime_seconds(void) { return jiffies / HZ; }
static bool ac;
struct e20 {
	u8 reg[0x900];
	int ops, writes, fail_at, unplug_at, corrupt_at, lost_at;
	int plug_at, key_at, external_at, timeout_at, fail_errno;
	unsigned int delay_ticks;
	bool stuck;
};
#include "e20/controls.h"
#include "e20/curves.h"
#include "e20/keyboard_logic.h"
#include "e20/bar_logic.h"

static const u8 balanced[] = {30, 30, 40, 50, 60};
static const u8 fast[] = {30, 33, 44, 55, 60};
static const u8 rgb[] = {36, 24, 1};
static const u8 silent[] = {30, 30, 36, 45, 60};

static struct e20 base(void)
{
	struct e20 ec = { .reg = {
		[0x740] = 15, [0x741] = 0x80, [0x742] = 31,
		[0x748] = 0x89, [0x74c] = 7, [0x765] = 0xc0,
		[0x751] = 0xa0, [0x752] = 0x6c,
		[0x490] = 7, [0x46a] = 35, [0x46b] = 60,
		[0x8e6] = 0x5b, [0x8e7] = 0x9f, [0x8e8] = 2,
		[0x43e] = 55, [0x44f] = 38,
	} };
	jiffies = 1;
	ac = true;
	return ec;
}

static int operation(struct e20 *ec)
{
	ec->ops++;
	jiffies += ec->delay_ticks ? ec->delay_ticks : 5;
	if (ec->unplug_at == ec->ops)
		ac = false;
	if (ec->plug_at == ec->ops)
		ac = true;
	if (ec->key_at == ec->ops)
		ec->reg[0x751] = 0x30;
	if (ec->external_at == ec->ops)
		ec->reg[0x741] |= 1;
	if (ec->timeout_at == ec->ops)
		jiffies += HZ * 3;
	if (ec->stuck || ec->fail_at == ec->ops)
		return ec->fail_errno ? ec->fail_errno : -EIO;
	return 0;
}

static int e20_read(struct e20 *ec, u16 reg, u16 *pair)
{
	int error;

	assert((unsigned)reg + 1 < ARRAY_SIZE(ec->reg));
	error = operation(ec);
	if (error)
		return error;
	*pair = ec->reg[reg] | ((u16)ec->reg[reg + 1] << 8);
	return 0;
}

static int e20_invoke(struct e20 *ec, u8 *request, u8 *answer)
{
	u16 reg = request[0] | ((u16)request[1] << 8);
	int i;

	assert(reg == E20_CONTROL || reg == E20_AP_REG || (reg >= E20_CURVE_BASE && reg <= 0x74b) ||
	       (reg == E20_IDLE_HIGH && !request[2] && ec->reg[reg]));
	for (i = 4; i < E20_LEN; i++)
		assert(!request[i]);
	assert(request[3] == ec->reg[reg + 1]);
	if (operation(ec))
		return -EIO;
	if (reg >= E20_CURVE_BASE && reg < E20_LIGHTBAR)
		assert(!(ec->reg[E20_AP_REG] & E20_AP));
	if (reg == E20_CONTROL)
		assert(request[2] == E20_BALANCED || request[2] == E20_ENTHUSIAST ||
		       request[2] == E20_OVERBOOST);
	if (reg == E20_AP_REG) {
		assert((request[2] ^ ec->reg[reg]) == 1);
		if (request[2] & 1)
			for (i = 0; i < 5; i++)
				assert(ec->reg[E20_CURVE_BASE + i] >= silent[i] * 2);
	}
	ec->reg[reg] = request[2];
	ec->writes++;
	memcpy(answer, request, E20_LEN);
	if (ec->corrupt_at == ec->ops)
		answer[0] ^= 0x40;
	return ec->lost_at == ec->ops ? -EIO : 0;
}

static bool e20_ac(void) { return ac; }
static int e20_bar_read(struct e20 *ec, u16 *value)
{
	if (!ac || !(ec->reg[0x765] & BIT(6)))
		return -ENODEV;
	return e20_read(ec, 0x748, value);
}

static void trial_tests(void)
{
	static const struct { int reg, bad; } guards[] = {
		{0x740, 0}, {0x741, 1}, {0x741, 32}, {0x741, 4}, {0x751, 0x20},
		{0x751, 0xe0}, {0x752, 0}, {0x490, 6}, {0x46a, 45}, {0x46b, 135},
		{0x8e6, 0}, {0x8e7, 0}, {0x8e8, 3}, {0x43e, 75}, {0x43e, 0},
		{0x44f, 68}, {0x44f, 0}, {0x45b, 8}, {0x69d, 1}, {0x783, 1},
		{0x784, 1}, {0x785, 1}, {0x78b, 1},
	};
	struct e20_trial t = { 0 };
	struct e20 ec, orig;
	int i, count, finish, k;
	unsigned int j;

	assert(e20_valid_points(silent));
	assert(e20_valid_points(balanced));
	assert(e20_valid_points(fast));
	for (i = 0; i < 5; i++)
		for (k = 0; k < 256; k++) {
			u8 p[5];
			memcpy(p, balanced, 5);
			p[i] = k;
			assert(e20_valid_points(p) == (k >= silent[i] && k <= 65 &&
			       (!i || k >= p[i - 1]) && (i == 4 || k <= p[i + 1])));
		}
	for (j = 0; j < ARRAY_SIZE(guards); j++) {
		ec = base();
		ec.reg[guards[j].reg] = guards[j].bad;
		assert(e20_curve_reason(e20_curve_guard(&ec, false)) && !ec.writes);
		assert(e20_curve_start(&ec, &t, balanced) && !ec.writes && !t.pending);
	}
	assert(!e20_curve_reason(-EIO) && !e20_curve_reason(-ETIMEDOUT));
	ec = base();
	assert(!strcmp(e20_curve_reason(e20_curve_guard(&ec, false)), "ready") && !ec.writes);
	ec.reg[0x43e] = 75;
	assert(!strcmp(e20_curve_reason(e20_curve_guard(&ec, false)), "warm") && !ec.writes);
	ec = base();
	ac = false;
	assert(e20_curve_start(&ec, &t, fast) && !ec.writes);
	ec = base();
	ec.timeout_at = 9;
	assert(e20_curve_start(&ec, &t, fast) == -ETIMEDOUT && !ec.writes);
	ec = orig = base();
	assert(!e20_curve_start(&ec, &t, balanced));
	assert(t.pending && t.active && t.armed && ec.writes == 6);
	count = ec.ops;
	assert(e20_curve_start(&ec, &t, silent) == -EBUSY);
	assert(!e20_curve_tick(&ec, &t) && t.active);
	jiffies = t.deadline;
	assert(!e20_curve_tick(&ec, &t) && !t.pending);
	assert(!memcmp(ec.reg, orig.reg, sizeof(ec.reg)));
	assert(!strcmp(t.event.reason, "expired") && t.event.attempts == 1);
	finish = ec.ops;
	assert(!e20_curve_release(&ec, &t) && ec.ops == finish);
	assert(!strcmp(t.event.reason, "expired") && t.event.attempts == 1);
	for (k = 0; k < 4; k++)
		for (i = 1; i <= finish; i++) {
			ec = orig = base();
			if (k == 0) ec.fail_at = i;
			if (k == 1) ec.corrupt_at = i;
			if (k == 2) ec.lost_at = i;
			if (k == 3) ec.unplug_at = i;
			if (!e20_curve_start(&ec, &t, balanced)) {
				e20_curve_tick(&ec, &t);
				jiffies = t.deadline;
			}
			e20_curve_tick(&ec, &t);
			assert(!e20_curve_tick(&ec, &t) && !t.pending);
			assert(!memcmp(ec.reg, orig.reg, sizeof(ec.reg)));
		}
	for (j = 0; j < ARRAY_SIZE(guards); j++) {
		ec = base();
		assert(!e20_curve_start(&ec, &t, fast));
		ec.reg[guards[j].reg] = guards[j].bad;
		if (guards[j].reg == E20_AP_REG) {
			if (guards[j].bad == 1) ec.reg[E20_AP_REG] = 0;
			else ec.reg[E20_AP_REG] |= 1;
		}
		assert(!e20_curve_tick(&ec, &t) && !t.pending);
		assert(!(ec.reg[E20_AP_REG] & 1));
	}
	ec = base();
	ec.reg[0x751] = 0xb0;
	ec.reg[0x8e8] = 1;
	jiffies = ULONG_MAX - 1000;
	assert(!e20_curve_start(&ec, &t, silent));
	assert(!e20_curve_tick(&ec, &t) && t.active);
	ec.stuck = true;
	assert(e20_curve_tick(&ec, &t) && !t.active && t.pending);
	ec.stuck = false;
	assert(!e20_curve_tick(&ec, &t) && !t.pending);
	ec = base();
	assert(!e20_curve_start(&ec, &t, silent));
	ec.reg[0x745] = 95;
	assert(!e20_curve_tick(&ec, &t) && !t.pending);
	assert(ec.reg[0x745] == 95 && ec.reg[0x741] == 0x80);
	ec = base();
	ec.external_at = 29;
	assert(e20_curve_start(&ec, &t, silent) && t.pending && !t.armed);
	assert(ec.reg[0x741] == 0x81);
	ec.reg[0x741] &= ~1;
	assert(!e20_curve_tick(&ec, &t) && !t.pending);
	ec = base();
	ec.key_at = 29;
	assert(e20_curve_start(&ec, &t, silent) && !t.pending && ec.reg[0x751] == 0x30);
	printf("Curve: %d guard cases, %d operations before activation returned, %d injected faults/transitions\n",
	       (int)ARRAY_SIZE(guards), count, 4 * finish);
}

static void bar_tests(void)
{
	struct e20 ec, orig;
	int i, j, count;

	ec = base();
	assert(!e20_bar_apply(&ec, rgb) && ec.writes == 4);
	assert(ec.reg[0x748] == 9 && !memcmp(ec.reg + 0x749, rgb, 3));
	count = ec.ops;
	assert(!e20_bar_apply(&ec, NULL) && ec.reg[0x748] == 0x89);
	assert(!memcmp(ec.reg + 0x749, rgb, 3));
	for (i = 0; i <= 255; i++) {
		ec = base();
		ec.reg[0x748] = i;
		if ((i & 0x32) == 0) {
			assert(!e20_bar_apply(&ec, rgb) && ec.reg[0x748] == (i & ~0x84));
			assert(!memcmp(ec.reg + 0x749, rgb, 3) && ec.reg[0x74c] == 7);
			assert(!e20_bar_apply(&ec, NULL));
			assert(ec.reg[0x748] == ((i & ~0x04) | 0x80));
			assert(!memcmp(ec.reg + 0x749, rgb, 3) && ec.reg[0x74c] == 7);
		} else {
			assert(e20_bar_apply(&ec, rgb) && !ec.writes);
			assert(e20_bar_apply(&ec, NULL) && !ec.writes);
		}
	}
	for (j = 0; j < 4; j++)
		for (i = 1; i <= count; i++) {
			ec = orig = base();
			if (!j) ec.fail_at = i;
			if (j == 1) ec.lost_at = i;
			if (j == 2) ec.corrupt_at = i;
			if (j == 3) ec.unplug_at = i;
			if (e20_bar_apply(&ec, rgb))
				assert(!memcmp(ec.reg, orig.reg, sizeof(ec.reg)));
			else
				assert(ec.reg[0x748] == 9 && !memcmp(ec.reg + 0x749, rgb, 3));
		}
	ec = base();
	assert(e20_bar_apply(&ec, (u8[]){0,0,0}) && !ec.writes);
	assert(e20_bar_apply(&ec, (u8[]){0,37,0}) && !ec.writes);
	ec.reg[0x751] |= 0x40;
	assert(e20_bar_apply(&ec, rgb) && !ec.writes);
	ec = base();
	ec.reg[0x765] = 0;
	assert(e20_bar_apply(&ec, rgb) && !ec.writes);
	ec = base();
	ec.reg[0x741] |= 1;
	assert(e20_bar_apply(&ec, rgb) && !ec.writes);
	printf("RGB: 256 control layouts, %d injected faults/transitions\n", 4 * count);
}

static struct e20 keyboard_base(unsigned int ticks)
{
	struct e20 ec = base();

	ec.reg[0x06e6] = 1;
	ec.reg[0x08a5] = ticks >> 8;
	ec.reg[0x08a6] = ticks;
	return ec;
}

static void refresh_tests(void)
{
	struct e20 ec, orig;
	bool issued;
	int i;

	for (i = 0; i <= 600; i++) {
		ec = orig = keyboard_base(i);
		assert(!e20_keyboard_refresh(&ec, &issued));
		if (i < 256)
			assert(ec.ops == 1);
		assert(issued == (i >= 256 && i < 595));
		assert(ec.writes == (int)issued);
		if (issued)
			orig.reg[0x08a5] = 0;
		assert(!memcmp(ec.reg, orig.reg, sizeof(ec.reg)));
	}
	for (i = 1; i <= 11; i++) {
		ec = keyboard_base(360);
		ec.fail_at = i;
		assert(e20_keyboard_refresh(&ec, &issued) == -EIO);
		assert(issued == (i >= 10));
		assert(ec.writes == (i == 11));
	}
	for (i = 1; i <= 9; i++) {
		ec = keyboard_base(360);
		ec.unplug_at = i;
		assert(!e20_keyboard_refresh(&ec, &issued) && !issued);
		ec = keyboard_base(360);
		ec.timeout_at = i;
		assert(!e20_keyboard_refresh(&ec, &issued) && !issued);
	}
	for (i = 0; i < 10; i++) {
		ec = keyboard_base(500);
		switch (i) {
		case 0: ac = false; break;
		case 1: ec.reg[0x490] = 0; break;
		case 2: ec.reg[0x741] = 1; break;
		case 3: ec.reg[0x741] = 4; break;
		case 4: ec.reg[0x741] = 32; break;
		case 5: ec.reg[0x06e6] = 0; break;
		case 6: ec.reg[0x751] |= 0x40; break;
		case 7: ec.reg[0x826] = 5; break;
		case 8: ec.reg[0x8a5] = 3; break;
		case 9: ec.reg[0x740] = 0; break;
		}
		e20_keyboard_refresh(&ec, &issued);
		assert(!issued && !ec.writes);
	}
	ec = keyboard_base(360);
	ec.lost_at = 10;
	assert(e20_keyboard_refresh(&ec, &issued) == -EIO && issued && ec.writes == 1);
	ec = keyboard_base(360);
	ec.corrupt_at = 10;
	assert(e20_keyboard_refresh(&ec, &issued) == -EIO && issued && ec.writes == 1);
}

static void keyboard_retry_tests(void)
{
	static const int errors[] = { -EIO, -EAGAIN, -ETIMEDOUT, -EBUSY };
	unsigned int failures;
	size_t i;

	for (i = 0; i < ARRAY_SIZE(errors); i++) {
		failures = 0;
		assert(e20_keyboard_delay(errors[i], false, &failures) == 5 * HZ);
		assert(e20_keyboard_delay(errors[i], false, &failures) == 15 * HZ);
		assert(e20_keyboard_delay(errors[i], false, &failures) == 120 * HZ);
		assert(e20_keyboard_delay(errors[i], false, &failures) == 120 * HZ);
		assert(!e20_keyboard_delay(errors[i], true, &failures));
		assert(e20_keyboard_delay(0, true, &failures) == 120 * HZ);
		assert(!failures);
	}
	assert(!e20_keyboard_delay(-EPROTO, false, &failures));
	assert(!e20_keyboard_delay(-ENODEV, false, &failures));
}

static void keyboard_tests(void)
{
	struct e20_keyboard kb;
	struct e20 ec = base();
	int i;

	ec.reg[0x06e6] = 1;
	ec.reg[0x0826] = 3;
	ec.reg[0x08a5] = 2;
	ec.reg[0x08a6] = 0x58;
	ec.reg[0x0741] = 4;
	assert(!e20_keyboard_read(&ec, &kb) && !ec.writes);
	assert(kb.ticks == 600 && kb.index == 3 && kb.flags == 4 && kb.state == 1);
	for (i = 1; i <= 5; i++) {
		ec = base();
		ec.fail_at = i;
		assert(e20_keyboard_read(&ec, &kb) == -EIO && !ec.writes);
	}
	ec = base();
	ec.external_at = 4;
	assert(e20_keyboard_read(&ec, &kb) == -EAGAIN && !ec.writes);
	ec = base();
	ec.reg[0x740] = 0;
	assert(e20_keyboard_read(&ec, &kb) == -ENODEV && !ec.writes);
}

int main(void)
{
	keyboard_tests();
	refresh_tests();
	keyboard_retry_tests();
	trial_tests();
	bar_tests();
	return 0;
}
