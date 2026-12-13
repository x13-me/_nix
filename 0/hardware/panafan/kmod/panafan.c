// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * panafan - Panasonic Let's Note EC power profile and fan control
 *
 * Copyright (C) 2026
 */

#define pr_fmt(fmt) KBUILD_MODNAME ": " fmt

#include <linux/acpi.h>
#include <linux/dmi.h>
#include <linux/hwmon.h>
#include <linux/init.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/platform_device.h>
#include <linux/platform_profile.h>
#include <linux/pm.h>

#define PANAFAN_EC_HID		"PNP0C09"

#define PANAFAN_EC88_WRITE	0xB5
#define PANAFAN_EC88_FAIL	0xFFFFFFFFULL
#define PANAFAN_REG_FAN_CURVE	0x79

#define PANAFAN_CURVE_COOL	0x00
#define PANAFAN_CURVE_QUIET	0x05

#define PANAFAN_FAN1		1

struct panafan {
	struct device *dev;
	acpi_handle ec;
	struct mutex lock;	/* serialises all EC access */
	enum platform_profile_option profile;
	u8 fan_curve;		/* cached: EC reg 0x79 is write-only */
	u8 pwm;			/* cached percent 0-100 */
	bool pwm_manual;
};

static const struct dmi_system_id panafan_dmi_table[] = {
	{
		.ident = "Panasonic CF-FV1",
		.matches = {
			DMI_MATCH(DMI_SYS_VENDOR, "Panasonic Corporation"),
			DMI_MATCH(DMI_PRODUCT_NAME, "CFFV1-1"),
		},
	},
	{ }
};
MODULE_DEVICE_TABLE(dmi, panafan_dmi_table);

static acpi_status panafan_ec_cb(acpi_handle handle, u32 level,
				 void *ctx, void **rv)
{
	acpi_handle *found = ctx;

	/* Only accept an EC that carries the Panasonic vendor methods. */
	if (!acpi_has_method(handle, "SEFM") ||
	    !acpi_has_method(handle, "SEPL") ||
	    !acpi_has_method(handle, "EC88") ||
	    !acpi_has_method(handle, "SEFD"))
		return AE_OK;

	*found = handle;
	return AE_CTRL_TERMINATE;
}

/*
 * Locate the EC by ACPI HID rather than by namespace path. The EC sits under
 * PC00 on some Let's Note models and PCI0 on others; looking it up by
 * PNP0C09 and probing for the vendor method names collapses that difference.
 */
static acpi_handle panafan_find_ec(void)
{
	acpi_handle found = NULL;

	acpi_get_devices(PANAFAN_EC_HID, panafan_ec_cb, &found, NULL);
	return found;
}

/*
 * SEFM, SEPL and SEFD return nothing, so acpi_evaluate_integer() would report
 * a successful call as a failure. Evaluate them with a NULL return buffer.
 *
 * All EC helpers below assume p->lock is already held by the caller.
 */
static int panafan_call_void(struct panafan *p, const char *method, u64 arg)
{
	union acpi_object in = {
		.integer = { .type = ACPI_TYPE_INTEGER, .value = arg },
	};
	struct acpi_object_list list = { .count = 1, .pointer = &in };
	acpi_status status;

	status = acpi_evaluate_object(p->ec, (acpi_string)method, &list, NULL);
	if (ACPI_FAILURE(status)) {
		dev_err(p->dev, "%s(%llu) failed: %s\n", method, arg,
			acpi_format_exception(status));
		return -EIO;
	}
	return 0;
}

static int panafan_call_sefd(struct panafan *p, u8 percent, u8 fan)
{
	union acpi_object in[2] = {
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = percent } },
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = fan } },
	};
	struct acpi_object_list list = { .count = 2, .pointer = in };
	acpi_status status;

	status = acpi_evaluate_object(p->ec, "SEFD", &list, NULL);
	if (ACPI_FAILURE(status)) {
		dev_err(p->dev, "SEFD(%u, %u) failed: %s\n", percent, fan,
			acpi_format_exception(status));
		return -EIO;
	}
	return 0;
}

/*
 * EC88(0xB5, reg, val, fan) writes val to EC register reg.
 *
 * The return value is packed by the firmware's EC87 as
 * ER07<<24 | ER06<<16 | ER05<<8 | ER04, and is 0xFFFFFFFF only when the
 * EC never cleared its command register. Anything else means the write
 * completed - notably 0xffff0000, which is a success, not a timeout.
 */
static int panafan_ec_write(struct panafan *p, u8 reg, u8 val, u8 extra)
{
	union acpi_object in[4] = {
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = PANAFAN_EC88_WRITE } },
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = reg } },
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = val } },
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = extra } },
	};
	struct acpi_object_list list = { .count = 4, .pointer = in };
	unsigned long long ret;
	acpi_status status;

	status = acpi_evaluate_integer(p->ec, "EC88", &list, &ret);
	if (ACPI_FAILURE(status)) {
		dev_err(p->dev, "EC88 failed: %s\n", acpi_format_exception(status));
		return -EIO;
	}
	if (ret == PANAFAN_EC88_FAIL) {
		dev_err(p->dev, "EC rejected write 0x%02x = 0x%02x\n", reg, val);
		return -EIO;
	}
	return 0;
}

static int panafan_set_power_mode(struct panafan *p, bool eco)
{
	int err;

	err = panafan_call_void(p, "SEFM", eco ? 1 : 0);
	if (err)
		return err;
	return panafan_call_void(p, "SEPL", eco ? 1 : 0);
}

static int panafan_set_fan_curve(struct panafan *p, u8 curve)
{
	int err;

	err = panafan_ec_write(p, PANAFAN_REG_FAN_CURVE, curve, 0);
	if (err)
		return err;
	p->fan_curve = curve;
	return 0;
}

static int panafan_set_fan_percent(struct panafan *p, u8 percent)
{
	int err;

	if (percent > 100)
		return -EINVAL;

	err = panafan_call_sefd(p, percent, PANAFAN_FAN1);
	if (err)
		return err;
	p->pwm = percent;
	return 0;
}

static int panafan_profile_probe(void *drvdata, unsigned long *choices)
{
	set_bit(PLATFORM_PROFILE_LOW_POWER, choices);
	set_bit(PLATFORM_PROFILE_BALANCED, choices);
	set_bit(PLATFORM_PROFILE_BALANCED_PERFORMANCE, choices);
	set_bit(PLATFORM_PROFILE_PERFORMANCE, choices);
	return 0;
}

static int panafan_profile_get(struct device *dev,
			       enum platform_profile_option *profile)
{
	struct panafan *p = dev_get_drvdata(dev);

	guard(mutex)(&p->lock);
	*profile = p->profile;
	return 0;
}

/*
 * Apply order matters. SEFM internally calls REFM, which rewrites the fan
 * curve register 0x79 from CEFM - so the curve must be written after the
 * power mode, never before, or it is immediately clobbered.
 *
 * The manual fan override is cleared first: a non-zero EC register 0x77
 * makes the EC ignore the 0x79 curve entirely, so a stale override would
 * silently suppress the new profile's fan behaviour while its power limits
 * went up.
 */
static int panafan_profile_set(struct device *dev,
			       enum platform_profile_option profile)
{
	struct panafan *p = dev_get_drvdata(dev);
	bool eco;
	u8 curve;
	int err;

	switch (profile) {
	case PLATFORM_PROFILE_PERFORMANCE:
		eco = false;
		curve = PANAFAN_CURVE_COOL;
		break;
	case PLATFORM_PROFILE_BALANCED_PERFORMANCE:
		eco = false;
		curve = PANAFAN_CURVE_QUIET;
		break;
	case PLATFORM_PROFILE_BALANCED:
		eco = true;
		curve = PANAFAN_CURVE_COOL;
		break;
	case PLATFORM_PROFILE_LOW_POWER:
		eco = true;
		curve = PANAFAN_CURVE_QUIET;
		break;
	default:
		return -EOPNOTSUPP;
	}

	guard(mutex)(&p->lock);

	err = panafan_set_fan_percent(p, 0);
	if (err)
		return err;
	p->pwm_manual = false;

	err = panafan_set_power_mode(p, eco);
	if (err)
		return err;

	err = panafan_set_fan_curve(p, curve);
	if (err)
		return err;

	p->profile = profile;
	return 0;
}

static const struct platform_profile_ops panafan_profile_ops = {
	.probe = panafan_profile_probe,
	.profile_get = panafan_profile_get,
	.profile_set = panafan_profile_set,
};

/* SEFD takes 0-100 percent; hwmon pwm is 0-255. Step size is 2 per _FIF. */
static u8 panafan_pwm_to_percent(long pwm)
{
	return DIV_ROUND_CLOSEST(pwm * 100, 255);
}

static long panafan_percent_to_pwm(u8 percent)
{
	return DIV_ROUND_CLOSEST(percent * 255, 100);
}

/*
 * There is deliberately no pwm2: fan channel 2 is advertised by firmware at
 * every level but measured dead, writes to it do nothing. There is no
 * fan1_input either: _FST reports Speed as a permanent 0xFFFFFFFF, so no RPM
 * exists to report.
 */
static umode_t panafan_hwmon_is_visible(const void *data,
					enum hwmon_sensor_types type,
					u32 attr, int channel)
{
	if (type == hwmon_pwm &&
	    (attr == hwmon_pwm_input || attr == hwmon_pwm_enable))
		return 0644;
	return 0;
}

static int panafan_hwmon_read(struct device *dev,
			      enum hwmon_sensor_types type,
			      u32 attr, int channel, long *val)
{
	struct panafan *p = dev_get_drvdata(dev);

	if (type != hwmon_pwm)
		return -EOPNOTSUPP;

	guard(mutex)(&p->lock);

	switch (attr) {
	case hwmon_pwm_input:
		*val = panafan_percent_to_pwm(p->pwm);
		return 0;
	case hwmon_pwm_enable:
		*val = p->pwm_manual ? 1 : 2;
		return 0;
	default:
		return -EOPNOTSUPP;
	}
}

static int panafan_hwmon_write(struct device *dev,
			       enum hwmon_sensor_types type,
			       u32 attr, int channel, long val)
{
	struct panafan *p = dev_get_drvdata(dev);
	int err;

	if (type != hwmon_pwm)
		return -EOPNOTSUPP;

	guard(mutex)(&p->lock);

	switch (attr) {
	case hwmon_pwm_input:
		if (val < 0 || val > 255)
			return -EINVAL;
		if (!p->pwm_manual)
			return -EBUSY;
		return panafan_set_fan_percent(p, panafan_pwm_to_percent(val));
	case hwmon_pwm_enable:
		if (val == 1) {
			p->pwm_manual = true;
			return 0;
		}
		if (val == 2) {
			err = panafan_set_fan_percent(p, 0);
			if (err)
				return err;
			p->pwm_manual = false;
			return 0;
		}
		return -EINVAL;
	default:
		return -EOPNOTSUPP;
	}
}

static const struct hwmon_ops panafan_hwmon_ops = {
	.is_visible = panafan_hwmon_is_visible,
	.read = panafan_hwmon_read,
	.write = panafan_hwmon_write,
};

static const struct hwmon_channel_info * const panafan_hwmon_info[] = {
	HWMON_CHANNEL_INFO(pwm, HWMON_PWM_INPUT | HWMON_PWM_ENABLE),
	NULL
};

static const struct hwmon_chip_info panafan_hwmon_chip = {
	.ops = &panafan_hwmon_ops,
	.info = panafan_hwmon_info,
};

static int panafan_probe(struct platform_device *pdev)
{
	struct panafan *p;

	p = devm_kzalloc(&pdev->dev, sizeof(*p), GFP_KERNEL);
	if (!p)
		return -ENOMEM;

	p->dev = &pdev->dev;
	p->ec = panafan_find_ec();
	if (!p->ec) {
		dev_err(p->dev, "no EC with Panasonic vendor methods found\n");
		return -ENODEV;
	}

	mutex_init(&p->lock);
	platform_set_drvdata(pdev, p);

	/*
	 * EC registers are write-only in practice, but CEFM is an AML variable
	 * and is readable. Derive the true initial profile from it rather than
	 * assuming one: CEFM == 0 means REFM last wrote curve 0x00.
	 */
	{
		unsigned long long cefm;
		acpi_status status;

		status = acpi_evaluate_integer(p->ec, "CEFM", NULL, &cefm);
		if (ACPI_SUCCESS(status) && cefm == 0) {
			p->profile = PLATFORM_PROFILE_PERFORMANCE;
			p->fan_curve = PANAFAN_CURVE_COOL;
		} else {
			p->profile = PLATFORM_PROFILE_LOW_POWER;
			p->fan_curve = PANAFAN_CURVE_QUIET;
		}
		p->pwm = 0;
		p->pwm_manual = false;
	}

	{
		struct device *ppdev;

		ppdev = devm_platform_profile_register(&pdev->dev, "panafan",
						       p, &panafan_profile_ops);
		if (IS_ERR(ppdev))
			return dev_err_probe(&pdev->dev, PTR_ERR(ppdev),
					     "failed to register platform profile\n");
	}

	{
		struct device *hwmon;

		hwmon = devm_hwmon_device_register_with_info(&pdev->dev,
							     "panafan", p,
							     &panafan_hwmon_chip,
							     NULL);
		if (IS_ERR(hwmon))
			return dev_err_probe(&pdev->dev, PTR_ERR(hwmon),
					     "failed to register hwmon\n");
	}

	dev_info(p->dev, "Panasonic EC methods found\n");
	return 0;
}

/*
 * The firmware's IETM.WAK re-runs REPL/REFM/REFD on wake, restoring
 * everything derived from CEFM, EPLE and PEN1. The one thing it clobbers is
 * a *direct* write to EC register 0x79 - which is exactly what our fan curve
 * is: REFM rewrites 0x79 from CEFM, overwriting it.
 *
 * Re-apply in the same order as profile_set, for the same reason.
 */
static int panafan_resume(struct device *dev)
{
	struct panafan *p = dev_get_drvdata(dev);
	bool eco = (p->profile == PLATFORM_PROFILE_BALANCED ||
		    p->profile == PLATFORM_PROFILE_LOW_POWER);
	int err;

	guard(mutex)(&p->lock);

	err = panafan_set_power_mode(p, eco);
	if (err)
		dev_warn(dev, "resume: power mode not restored: %d\n", err);

	err = panafan_set_fan_curve(p, p->fan_curve);
	if (err)
		dev_warn(dev, "resume: fan curve not restored: %d\n", err);

	if (p->pwm_manual) {
		err = panafan_set_fan_percent(p, p->pwm);
		if (err)
			dev_warn(dev, "resume: fan override not restored: %d\n", err);
	}

	return 0;
}

static DEFINE_SIMPLE_DEV_PM_OPS(panafan_pm_ops, NULL, panafan_resume);

static struct platform_driver panafan_driver = {
	.driver = {
		.name = "panafan",
		.pm = pm_sleep_ptr(&panafan_pm_ops),
	},
	.probe = panafan_probe,
};

static struct platform_device *panafan_pdev;

static int __init panafan_init(void)
{
	int err;

	if (!dmi_check_system(panafan_dmi_table)) {
		pr_info("unsupported model, not loading\n");
		return -ENODEV;
	}

	err = platform_driver_register(&panafan_driver);
	if (err)
		return err;

	panafan_pdev = platform_device_register_simple("panafan", -1, NULL, 0);
	if (IS_ERR(panafan_pdev)) {
		platform_driver_unregister(&panafan_driver);
		return PTR_ERR(panafan_pdev);
	}

	return 0;
}

static void __exit panafan_exit(void)
{
	platform_device_unregister(panafan_pdev);
	platform_driver_unregister(&panafan_driver);
}

module_init(panafan_init);
module_exit(panafan_exit);

MODULE_DESCRIPTION("Panasonic Let's Note EC power profile and fan control");
MODULE_LICENSE("GPL");
