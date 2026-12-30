// SPDX-License-Identifier: GPL-2.0-only
#define main run_controls_tests
#include "test_controls.c"
#undef main
#include "e20/sample.h"

static struct e20 example(void)
{
	struct e20 ec = base();

	ec.reg[0x464] = 0x08;
	ec.reg[0x465] = 0x10;
	ec.reg[0x46c] = 0x09;
	ec.reg[0x46d] = 0xff;
	return ec;
}

static void pair_tests(void)
{
	struct e20_cache c = { 0 };
	struct e20 ec = example();
	int at;

	assert(!e20_read_pair(&ec, &c, false));
	assert(ec.ops == 2 && c.rpm[0] == 2064 && c.rpm[1] == 2559);
	assert(!e20_read_pair(&ec, &c, false) && ec.ops == 2);
	assert(!e20_read_pair(&ec, &c, true) && ec.ops == 6);
	assert(c.mode == E20_BALANCED && c.with_mode);
	assert(!e20_read_pair(&ec, &c, false) && ec.ops == 6);
	jiffies = c.fans_at + HZ;
	ec.reg[0x465]++;
	assert(!e20_read_pair(&ec, &c, true) && ec.ops == 10 && c.rpm[0] == 2065);
	e20_invalidate(&c);
	assert(!c.fans_valid);
	jiffies = ULONG_MAX - 5;
	assert(!e20_read_pair(&ec, &c, true));
	assert(!e20_read_pair(&ec, &c, false) && ec.ops == 14);
	jiffies = c.fans_at + HZ;
	assert(!e20_read_pair(&ec, &c, true) && ec.ops == 18);
	for (at = 1; at <= 4; at++) {
		e20_invalidate(&c);
		ec = example();
		ec.fail_at = at;
		assert(e20_read_pair(&ec, &c, true) == -EIO && !c.fans_valid);
		ec = example();
		ec.timeout_at = at;
		assert(e20_read_pair(&ec, &c, true) == -ETIMEDOUT && !c.fans_valid);
		ec = example();
		ec.unplug_at = at;
		assert(e20_read_pair(&ec, &c, true) == -EAGAIN && !c.fans_valid);
		if (at >= 2) {
			ec = example();
			ec.key_at = at;
			assert(e20_read_pair(&ec, &c, true) == -EAGAIN && !c.fans_valid);
		}
	}
	ec = example();
	ec.reg[E20_CONTROL] = E20_BOOT_BALANCED;
	ec.key_at = 6;
	assert(e20_read_pair(&ec, &c, true) == -EAGAIN && !c.fans_valid);
	ec = example();
	ec.reg[0x46c] = 0xff;
	assert(e20_read_pair(&ec, &c, true) == -ERANGE && !c.fans_valid);
	assert(!ec.writes);
}

static void temperatures(void)
{
	struct e20_cache c = { 0 };
	struct e20 ec;
	int i, k;
	long val;

	for (k = 0; k <= 1; k++)
		for (i = 0; i < 256; i++) {
			ec = example();
			e20_invalidate(&c);
			ec.reg[k ? 0x44f : 0x43e] = i;
			val = -1;
			if (i && i <= 125) {
				assert(!e20_temperature(&ec, &c, k, &val));
				assert(val == i * 1000L);
				assert(!e20_temperature(&ec, &c, k, &val));
			} else {
				assert(e20_temperature(&ec, &c, k, &val) == -ENODATA);
				assert(val == -1 && !c.temp_valid[k]);
			}
			assert(!ec.writes && ec.ops == (k ? 5 : 1));
		}
	for (i = 1; i <= 5; i++) {
		ec = example();
		ec.fail_at = i;
		assert(e20_temperature(&ec, &c, 1, &val) == -EIO && !c.temp_valid[1]);
		ec = example();
		ec.timeout_at = i;
		assert(e20_temperature(&ec, &c, 1, &val) == -ETIMEDOUT && !c.temp_valid[1]);
	}
	ec = example();
	ec.reg[0x44f] = 32;
	ec.reg[0x45b] = BIT(3);
	assert(e20_temperature(&ec, &c, 1, &val) == -ENODATA);
	ec.reg[0x45b] = 0;
	ec.reg[0x69d] = 1;
	assert(e20_temperature(&ec, &c, 1, &val) == -ENODATA);
	ec.reg[0x69d] = 0;
	assert(!e20_temperature(&ec, &c, 1, &val) && val == 32000);
	jiffies += HZ;
	ec.reg[0x69d] = 10;
	assert(e20_temperature(&ec, &c, 1, &val) == -ENODATA);
	assert(!c.temp_valid[1]);
	assert(e20_temperature(&ec, &c, 2, &val) == -EOPNOTSUPP);
	assert(!ec.writes);
}

int main(void)
{
	pair_tests();
	temperatures();
	puts("Telemetry: coherent RPM, cache reuse, timeout, wrap, 512 temperature cases");
	return 0;
}
