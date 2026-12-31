// SPDX-License-Identifier: GPL-2.0-only
#include "e20.h"

#include "wmi_transport.h"

/* Do not retry a write with an uncertain result. Only the read-only
 * presentation paths use cached values. Invalidate even on a lost reply.
 */
int e20_invoke(struct e20 *ec, u8 *request, u8 *answer)
{
	u64 start;
	int ret;

	e20_invalidate(&ec->cache);
	if (ec->blocked)
		return -EBUSY;
	start = ktime_get_ns();
	ret = e20_wire_invoke(ec, request, answer);
	e20_elapsed(&ec->stats.wire, start);
	ec->stats.writes++;
	if (ret || memcmp(request, answer, 6))
		ec->stats.errors++;
	return ret;
}

int e20_read(struct e20 *ec, u16 reg, u16 *pair)
{
	u64 start;
	int ret;

	if (ec->blocked)
		return -EBUSY;
	start = ktime_get_ns();
	ret = e20_wire_read(ec, reg, pair);
	e20_elapsed(&ec->stats.wire, start);
	if (ret) {
		ec->stats.errors++;
		e20_invalidate(&ec->cache);
	}
	return ret;
}

static bool e20_supply_is(int expected)
{
	struct power_supply *supply = power_supply_get_by_name("AC0");
	union power_supply_propval val;
	int ret;

	if (IS_ERR_OR_NULL(supply))
		return false;
	ret = power_supply_get_property(supply, POWER_SUPPLY_PROP_ONLINE, &val);
	power_supply_put(supply);
	return !ret && val.intval == expected;
}

bool e20_ac(void)
{
	return e20_supply_is(1);
}

/* Failure to read AC0 must never count as a positive battery reading. */
bool e20_on_battery(void)
{
	return e20_supply_is(0);
}
