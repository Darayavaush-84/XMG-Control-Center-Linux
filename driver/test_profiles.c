// SPDX-License-Identifier: GPL-2.0-only
#define main run_controls_tests
#include "test_controls.c"
#undef main
#include "e20/profile_logic.h"

static void protocol(void)
{
	static const char *const invalid[] = {
		"", "boost", "auto", "balanced", "balanced:boost", "balanced:auto",
		"balanced:", ":overboost", "balanced:overboost:", "balanced:balanced\n\n",
		"balanced :overboost", "balanced:Overboost", "overboost:balanced ",
		"auto:enthusiast", "B0:balanced", "balanced:enthusiast:balanced"
	};
	static const u8 modes[] = { E20_BALANCED, E20_ENTHUSIAST, E20_OVERBOOST };
	const char embedded[] = "balanced:enthusiast\0extra";
	size_t i, k;
	u8 before, after;
	char cmd[64];

	for (i = 0; i < ARRAY_SIZE(invalid); i++)
		assert(e20_parse_profiles(invalid[i], strlen(invalid[i]), &before, &after));
	assert(e20_parse_profiles(embedded, sizeof(embedded)-1, &before, &after));
	for (i = 0; i < ARRAY_SIZE(modes); i++)
		for (k = 0; k < ARRAY_SIZE(modes); k++) {
			struct e20 ec = base();
			int n = snprintf(cmd, sizeof(cmd), "%s:%s\n",
					 e20_name(modes[i]), e20_name(modes[k]));

			assert(!e20_parse_profiles(cmd, n, &before, &after));
			assert(before == modes[i] && after == modes[k]);
			assert(!e20_parse_profiles(cmd, n - 1, &before, &after));
			ec.reg[E20_CONTROL] = before;
			assert(!e20_switch_profile(&ec, before, after));
			assert(ec.writes == (before != after));
			assert(ec.reg[E20_CONTROL] == after);
		}
}

static void concurrent(u8 initial)
{
	struct e20 ref = base(), ec;
	int i, write;

	ref.reg[E20_CONTROL] = initial;
	assert(!e20_switch_profile(&ref, E20_BALANCED, E20_ENTHUSIAST));
	write = ref.ops - 1;
	for (i = 1; i < write; i++) {
		ec = base();
		ec.reg[E20_CONTROL] = initial;
		ec.key_at = i;
		assert(e20_switch_profile(&ec, E20_BALANCED, E20_ENTHUSIAST) == -EAGAIN);
		assert(!ec.writes && ec.reg[E20_CONTROL] == E20_OVERBOOST);
		ec = base();
		ec.reg[E20_CONTROL] = initial;
		ec.timeout_at = i;
		assert(e20_switch_profile(&ec, E20_BALANCED, E20_ENTHUSIAST) == -ETIMEDOUT);
		assert(!ec.writes);
		ec = base();
		ec.reg[E20_CONTROL] = initial;
		ec.unplug_at = i;
		assert(e20_switch_profile(&ec, E20_BALANCED, E20_ENTHUSIAST));
		assert(!ec.writes);
	}
	for (i = 1; i <= ref.ops; i++) {
		ec = base();
		ec.reg[E20_CONTROL] = initial;
		ec.fail_at = i;
		assert(e20_switch_profile(&ec, E20_BALANCED, E20_ENTHUSIAST) == -EIO);
		assert(ec.writes == (i > write));
	}
	for (i = 0; i < 3; i++) {
		ec = base();
		ec.reg[E20_CONTROL] = initial;
		if (i == 0)
			ec.corrupt_at = write;
		else if (i == 1)
			ec.lost_at = write;
		else
			ec.key_at = write + 1;
		assert(e20_switch_profile(&ec, E20_BALANCED, E20_ENTHUSIAST) == -EIO);
		assert(ec.writes == 1);
		if (i == 2)
			assert(ec.reg[E20_CONTROL] == E20_OVERBOOST);
	}
}

int main(void)
{
	struct e20 ec;
	int i;

	protocol();
	concurrent(E20_BALANCED);
	concurrent(E20_BOOT_BALANCED);
	for (i = 0; i < 256; i++) {
		ec = base();
		ec.reg[E20_CONTROL] = i;
		if (i != E20_BALANCED && i != E20_BOOT_BALANCED)
			assert(e20_switch_profile(&ec, E20_BALANCED, E20_ENTHUSIAST));
		assert(!ec.writes);
		ec = base();
		if (i != E20_BALANCED && i != E20_ENTHUSIAST && i != E20_OVERBOOST)
			assert(e20_switch_profile(&ec, E20_BALANCED, i) == -EINVAL);
		assert(!ec.writes);
	}
	ec = base();
	ec.reg[E20_CONTROL] = E20_BOOT_BALANCED;
	ec.reg[0x46a] = 45;
	assert(e20_switch_profile(&ec, E20_BALANCED, E20_OVERBOOST) == -EPROTO);
	assert(!ec.writes);
	ec = base();
	ec.reg[0x490] = 6;
	assert(e20_switch_profile(&ec, E20_BALANCED, E20_OVERBOOST) == -ENODEV);
	assert(!ec.writes);
	ec = base();
	ec.external_at = 3;
	assert(e20_switch_profile(&ec, E20_BALANCED, E20_OVERBOOST) == -EBUSY);
	assert(!ec.writes);
	puts("Profiles: 3 x 3, 256 raw inputs/targets, A0/B0 WMI races and uncertain delivery");
	return 0;
}
