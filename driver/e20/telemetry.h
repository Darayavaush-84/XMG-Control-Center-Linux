/* SPDX-License-Identifier: GPL-2.0-only */
/* Included after e20_read(). The caller holds ec->lock for the entire sample.
 * The order also defines the fixed, read-only WMI allowlist. No fan output,
 * IO pin, flash, battery control or caller-supplied address is accessed.
 */
#ifndef XMG_E20_TELEMETRY_H
#define XMG_E20_TELEMETRY_H

struct e20_sample {
	u8 mode, ac, flags, pl1, pl2;
	u16 family;
	u8 variant, cpu, gpu, cpu_step, gpu_step, cpu_request, gpu_request;
	u8 target, spinup, cooldown, startup, power_wait;
	u8 gpu_misses, gpu_skip;
	u8 cpu_code, gpu_code, limit_code, cap1, cap2;
	u16 rpm1, rpm2;
};

/* Keep the battery and thermal sampling budgets separate. Neither reader
 * participates in normal periodic monitoring.
 */
struct e20_pack {
	u16 design, full, counter;
};

static int e20_collect_battery(struct e20 *ec, struct e20_pack *s)
{
	static const u16 reg[] = {
		0x0740, 0x0490, 0x0402, 0x0404, 0x04a6,
		0x0404, 0x0402, 0x0490, 0x0740,
	};
	unsigned long start = jiffies;
	u16 v[9];
	int i, ret;

	if (ec->blocked || ec->trial.pending)
		return -EBUSY;
	if (ec->last_pack && time_before(start, ec->last_pack + 3 * HZ))
		return -EAGAIN;
	ec->last_pack = start;
	for (i = 0; i < 9; i++) {
		ret = e20_read(ec, reg[i], &v[i]);
		if (ret)
			return ret;
		if (time_after_eq(jiffies, start + 2 * HZ))
			return -ETIMEDOUT;
		if (i == 0 && (u8)v[0] != E20_PROJECT)
			return -ENODEV;
		/* ECXP.BPST and BSOK must both be set. */
		if (i == 1 && (v[1] & 6) != 6)
			return -ENODATA;
	}
	if (v[0] != v[8] || ((v[1] ^ v[7]) & 7) || v[2] != v[6] || v[3] != v[5])
		return -EAGAIN;
	if (!v[2] || !v[3] || v[2] == 0xffff || v[3] == 0xffff)
		return -ENODATA;
	/* Preserve the raw XIF1, XIF2 and CYCN words. Do not mix them with
	 * the rescaled values reported via ACPI or infer a charging mode.
	 */
	*s = (struct e20_pack){ .design = v[2], .full = v[3], .counter = v[4] };
	return 0;
}

static int e20_collect(struct e20 *ec, struct e20_sample *s)
{
	enum {
		PROJECT, PROFILE, POWER, LIMITS, TABLE, VARIANT, CPU, GPU_SKIP, GPU, GPU_MISSES,
		CPU_STEP, GPU_STEP, TARGET, SPINUP, COOLDOWN, RPM1, RPM2,
		STARTUP, POWER_WAIT, CPU_CODE, GPU_CODE, CAP1, CAP2,
		LIMITS_END, POWER_END, PROFILE_END, PROJECT_END,
		COUNT
	};
	static const u16 reg[COUNT] = {
		[PROJECT] = 0x0740, [PROFILE] = E20_CONTROL,
		[POWER] = 0x0490, [LIMITS] = 0x046a,
		[TABLE] = 0x08e6, [VARIANT] = 0x08e8,
		[CPU] = 0x043e, [GPU_SKIP] = 0x045b,
		[GPU] = 0x044f, [GPU_MISSES] = 0x069d,
		[CPU_STEP] = 0x0460, [GPU_STEP] = 0x0468,
		[TARGET] = 0x0670, [SPINUP] = 0x0672, [COOLDOWN] = 0x0986,
		[RPM1] = 0x0464, [RPM2] = 0x046c,
		[STARTUP] = 0x09ee, [POWER_WAIT] = 0x080f,
		[CPU_CODE] = 0x0620, [GPU_CODE] = 0x0626,
		[CAP1] = 0x0874, [CAP2] = 0x087c,
		[LIMITS_END] = 0x046a, [POWER_END] = 0x0490,
		[PROFILE_END] = E20_CONTROL, [PROJECT_END] = 0x0740
	};
	unsigned long start = jiffies;
	u16 v[COUNT];
	int i, ret;

	/* Never compete with a pending curve release. Rate-limit failures too. */
	if (ec->blocked || ec->trial.pending)
		return -EBUSY;
	if (ec->last_diagnostic &&
	    time_before(start, ec->last_diagnostic + 3 * HZ))
		return -EAGAIN;
	ec->last_diagnostic = start;
	for (i = 0; i < COUNT; i++) {
		ret = e20_read(ec, reg[i], &v[i]);
		if (ret)
			return ret;
		if (time_after_eq(jiffies, start + 2 * HZ))
			return -ETIMEDOUT;
		if (i == PROJECT && (u8)v[i] != E20_PROJECT)
			return -ENODEV;
		if (i == PROFILE) {
			if ((v[i] >> 8) != E20_NEIGHBOUR || !e20_name((u8)v[i] & ~E20_BOOST))
				return -EPROTO;
			if (v[i] & E20_BOOST)
				return -EBUSY;
		}
	}
	/* WMI reads pairs sequentially. Reject a visible change of context.
	 * The EC can still update a temperature or a step during this interval.
	 */
	if (v[PROJECT] != v[PROJECT_END] || v[PROFILE] != v[PROFILE_END] ||
	    ((v[POWER] ^ v[POWER_END]) & 1) || v[LIMITS] != v[LIMITS_END])
		return -EAGAIN;
	if (swab16(v[RPM1]) > 12000 || swab16(v[RPM2]) > 12000)
		return -ERANGE;

	/* B0 is a raw observation here. This path never confers permission
	 * to issue a command and does not change validation in e20_mode().
	 */
	*s = (struct e20_sample) {
		.mode = v[PROFILE], .ac = v[POWER] & 1, .flags = (v[PROJECT] >> 8) & 0x21,
		.pl1 = v[LIMITS], .pl2 = v[LIMITS] >> 8,
		.family = swab16(v[TABLE]), .variant = v[VARIANT],
		.cpu = v[CPU], .gpu = v[GPU],
		.cpu_step = v[CPU_STEP], .gpu_step = v[GPU_STEP],
		.cpu_request = v[CPU_STEP] >> 8, .gpu_request = v[GPU_STEP] >> 8,
		.target = v[TARGET], .spinup = v[SPINUP], .cooldown = v[COOLDOWN],
		.rpm1 = swab16(v[RPM1]), .rpm2 = swab16(v[RPM2]),
		.startup = v[STARTUP], .power_wait = v[POWER_WAIT],
		/* EC 1.18 can skip a GPU update on GC6I or substitute 32
		 * on the tenth failed transaction. Report both hints separately.
		 */
		.gpu_misses = v[GPU_MISSES], .gpu_skip = (v[GPU_SKIP] >> 3) & 1,
		/* 045c is the other half of the 045b pair. These are candidate
		 * limits, separate from the mode and from the published PL pair.
		 */
		.cpu_code = v[CPU_CODE], .gpu_code = v[GPU_CODE],
		.limit_code = v[GPU_SKIP] >> 8, .cap1 = v[CAP1], .cap2 = v[CAP2]
	};
	return 0;
}
#endif
