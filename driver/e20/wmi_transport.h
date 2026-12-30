/* SPDX-License-Identifier: GPL-2.0-only */
/* Fixed BC transaction layout for both WMI kernel APIs. */
#ifndef XMG_E20_WMI_TRANSPORT_H
#define XMG_E20_WMI_TRANSPORT_H

static int e20_wire_invoke(struct e20 *ec, u8 *request, u8 *answer)
{
#ifdef E20_WMI_BUFFER
	struct wmi_buffer in = { .data = request, .length = E20_LEN };
	struct wmi_buffer out = {};
	int ret;

	ret = wmidev_invoke_method(ec->wdev, 0, 4, &in, &out, E20_LEN);
	if (ret)
		return ret;
	if (out.length == E20_LEN && out.data)
		memcpy(answer, out.data, E20_LEN);
	else
		ret = -EIO;
	kfree(out.data);
	return ret;
#else
	struct acpi_buffer in = { E20_LEN, request };
	struct acpi_buffer out = { ACPI_ALLOCATE_BUFFER, NULL };
	union acpi_object *obj;
	acpi_status status;
	int ret = -EIO;

	status = wmidev_evaluate_method(ec->wdev, 0, 4, &in, &out);
	obj = out.pointer;
	if (ACPI_SUCCESS(status) && obj && obj->type == ACPI_TYPE_BUFFER &&
	    obj->buffer.length == E20_LEN && obj->buffer.pointer) {
		memcpy(answer, obj->buffer.pointer, E20_LEN);
		ret = 0;
	}
	kfree(obj);
	return ret;
#endif
}

/* AMW0.WMBC, method 4. SAC1=0x100 selects RKBC. */
static int e20_wire_read(struct e20 *ec, u16 reg, u16 *pair)
{
	u8 request[E20_LEN] = { reg & 0xff, reg >> 8, [5] = 1 };
	u8 data[E20_LEN];
	int ret = e20_wire_invoke(ec, request, data);

	if (ret)
		return ret;
	if ((data[0] == 0xfe && data[1] == 0xfe) ||
	    data[2] || data[3] || data[4] || data[5])
		return -EIO;
	*pair = data[0] | (data[1] << 8);
	return 0;
}

#endif
