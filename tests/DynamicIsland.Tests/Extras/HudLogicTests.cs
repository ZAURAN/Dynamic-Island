using DynamicIsland.Features.Battery;
using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Extras;

public sealed class BatteryAlertsTests
{
    readonly BatteryAlerts _a = new();

    [Fact]
    public void The_first_reading_is_a_silent_baseline_even_when_plugged_or_low()
    {
        Assert.Equal(BatteryAlert.None, new BatteryAlerts().Update(15, charging: true));
        Assert.Equal(BatteryAlert.None, new BatteryAlerts().Update(8, charging: false));
    }

    [Fact]
    public void Plugging_in_alerts_once()
    {
        _a.Update(60, false);
        Assert.Equal(BatteryAlert.Charging, _a.Update(60, true));
        Assert.Equal(BatteryAlert.None, _a.Update(60, true));
        Assert.Equal(BatteryAlert.None, _a.Update(61, true));
    }

    [Fact]
    public void Each_threshold_alerts_once_while_discharging()
    {
        _a.Update(25, false);
        Assert.Equal(BatteryAlert.None, _a.Update(21, false));
        Assert.Equal(BatteryAlert.Low, _a.Update(20, false));
        Assert.Equal(BatteryAlert.None, _a.Update(19, false));
        Assert.Equal(BatteryAlert.None, _a.Update(11, false));
        Assert.Equal(BatteryAlert.Critical, _a.Update(10, false));
        Assert.Equal(BatteryAlert.None, _a.Update(9, false));
    }

    [Fact]
    public void Dropping_straight_below_10_gives_only_the_critical_alert()
    {
        _a.Update(25, false);
        Assert.Equal(BatteryAlert.Critical, _a.Update(9, false));
        Assert.Equal(BatteryAlert.None, _a.Update(8, false));
    }

    [Fact]
    public void Charging_above_20_rearms_the_thresholds()
    {
        _a.Update(25, false);
        Assert.Equal(BatteryAlert.Low, _a.Update(19, false));
        Assert.Equal(BatteryAlert.Charging, _a.Update(19, true));
        Assert.Equal(BatteryAlert.None, _a.Update(50, true));
        Assert.Equal(BatteryAlert.None, _a.Update(50, false));
        Assert.Equal(BatteryAlert.Low, _a.Update(20, false));
    }

    [Fact]
    public void No_low_alert_while_charging()
    {
        _a.Update(30, true);
        Assert.Equal(BatteryAlert.None, _a.Update(15, true));
    }
}

public sealed class KeyboardLayoutTests
{
    [Theory]
    [InlineData(0x0419, "RU", "Русская")]
    [InlineData(0x0409, "EN", "English")]
    [InlineData(0x0407, "DE", "Deutsch")]
    public void Describes_a_layout_by_language_id(int langId, string code, string name) =>
        Assert.Equal((code, name), KeyboardService.DescribeLayout(langId));
}

public sealed class PrivacyParsingTests
{
    [Theory]
    [InlineData("C:#Program Files#Google#Chrome#Application#chrome.exe", "Chrome")]
    [InlineData("C:#Users#me#AppData#Local#Zoom#bin#Zoom.exe", "Zoom")]
    [InlineData("Microsoft.WindowsCamera_8wekyb3d8bbwe", "WindowsCamera")]
    [InlineData("Microsoft.Windows.Cortana_cw5n1h2txyewy", "Cortana")]
    public void Names_the_app_from_its_consent_store_key(string key, string expected) =>
        Assert.Equal(expected, PrivacyService.AppNameFromKey(key));

    [Fact]
    public void In_use_means_started_and_not_stopped()
    {
        var (inUse, app) = PrivacyService.FindActive(
        [
            ("Old.App_x", 100L, 200L),                       // used and released
            ("Never.App_x", 0L, 0L),                         // never used
            ("C:#Tools#rec.exe", 300L, 0L),                  // running now
        ]);
        Assert.True(inUse);
        Assert.Equal("Rec", app);
    }

    [Fact]
    public void Nothing_in_use_gives_no_app()
    {
        var (inUse, app) = PrivacyService.FindActive([("A.B_x", 5L, 6L)]);
        Assert.False(inUse);
        Assert.Null(app);
    }
}

public sealed class DownloadNamesTests
{
    [Theory]
    [InlineData("report.pdf", true)]
    [InlineData("setup.exe", true)]
    [InlineData("Unconfirmed 123456.crdownload", false)]
    [InlineData("video.mp4.part", false)]
    [InlineData("archive.zip.PART", false)]
    [InlineData("file.tmp", false)]
    [InlineData("desktop.ini", false)]
    [InlineData(".hidden", false)]
    [InlineData("~$doc.docx", false)]
    [InlineData("", false)]
    public void Only_finished_files_count(string name, bool finished) =>
        Assert.Equal(finished, DynamicIsland.Features.Downloads.DownloadNames.IsFinished(name));
}
