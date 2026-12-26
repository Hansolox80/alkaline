using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using LibreHardwareMonitor.Hardware;

namespace Alkaline.Sensors;

/// <summary>
/// Reads the deep sensors and controls the motherboard fans for alkaline.
/// Protocol: one JSON line per message. Input: interval, set, default. Output: hello, data, error.
/// The texts a person sees are written by alkaline, in the language of the app: from here go only codes and data.
/// Without stdin (alkaline exited or crashed), gives the fans back to automatic control and ends.
/// </summary>
internal static class Program
{
    /// A fan whose order isn't renewed for this long goes back to automatic, even if alkaline hangs.
    private static readonly TimeSpan ControlLease = TimeSpan.FromSeconds(20);

    private static readonly BlockingCollection<Dictionary<string, object>?> Inbox = new();
    private static readonly Dictionary<string, (IControl Control, TimeSpan Renewed)> Held = new();
    /// Time since the start. The clock of Windows can be set back, and then nothing would happen until it caught up.
    private static readonly Stopwatch Clock = Stopwatch.StartNew();
    private static TextWriter _out = TextWriter.Null;

    private static int Main(string[] args)
    {
        _out = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false), 64 * 1024) { AutoFlush = false };
        new Thread(ReadCommands) { IsBackground = true, Name = "input" }.Start();
        if (args.Length > 0 && int.TryParse(args[0], out int parent))
            WatchParent(parent);

        var computer = new Computer
        {
            IsCpuEnabled = true,
            IsMotherboardEnabled = true,
            IsMemoryEnabled = true,
            IsControllerEnabled = true,
            IsPsuEnabled = true,
        };
        try
        {
            computer.Open();
            Send(new JsonLine("hello").Text("version", typeof(Computer).Assembly.GetName().Version.ToString(3)));
            Loop(computer);
            return 0;
        }
        catch (Exception e)
        {
            Send(new JsonLine("error").Text("code", "read").Text("message", e.Message));
            return 1;
        }
        finally
        {
            ReleaseAll();
            // `Close` also restores the original registers of the Super I/O chip.
            computer.Close();
        }
    }

    private static void Loop(Computer computer)
    {
        var limits = LimitReasons.TryCreate(computer);
        var interval = TimeSpan.FromSeconds(1);
        var next = Clock.Elapsed;
        while (true)
        {
            // Orders come before the next reading: on a slow board, the readings alone take all the time, and a fan
            // would never be given back.
            TimeSpan wait = next - Clock.Elapsed;
            if (Inbox.TryTake(out var cmd, wait > TimeSpan.Zero ? wait : TimeSpan.Zero))
            {
                if (cmd is null)
                    return;
                Handle(computer, cmd, ref interval);
                continue;
            }
            next = Clock.Elapsed + interval;
            ReleaseExpired();
            Publish(computer, limits);
        }
    }

    private static void Handle(Computer computer, Dictionary<string, object> cmd, ref TimeSpan interval)
    {
        string id = cmd.TryGetValue("id", out object? i) ? i?.ToString() ?? "" : "";
        try
        {
            switch (cmd.TryGetValue("cmd", out object? c) ? c as string : null)
            {
                case "interval":
                    interval = TimeSpan.FromMilliseconds(Math.Max(250, Math.Min(10_000, Convert.ToDouble(cmd["ms"]))));
                    break;
                case "set":
                    if (Controls(computer).FirstOrDefault(x => x.Identifier.ToString() == id) is { } control)
                    {
                        float v = Convert.ToSingle(cmd["value"]);
                        // Noted before: a board can fail halfway, and the fan has to be given back all the same.
                        Held[id] = (control, Clock.Elapsed);
                        control.SetSoftware(Math.Max(control.MinSoftwareValue, Math.Min(control.MaxSoftwareValue, v)));
                    }
                    break;
                case "default":
                    if (Held.TryGetValue(id, out var h))
                    {
                        h.Control.SetDefault();
                        Held.Remove(id);
                    }
                    break;
            }
        }
        catch (Exception e)
        {
            Send(new JsonLine("error").Text("code", "command").Text("message", e.Message));
        }
    }

    private static void ReleaseExpired()
    {
        TimeSpan limit = Clock.Elapsed - ControlLease;
        foreach (string id in Held.Where(h => h.Value.Renewed < limit).Select(h => h.Key).ToList())
        {
            Held[id].Control.SetDefault();
            Held.Remove(id);
        }
    }

    private static void ReleaseAll()
    {
        foreach (var h in Held.Values)
        {
            try
            {
                h.Control.SetDefault();
            }
            catch (Exception)
            {
                // Goes on: the other fans still have to be given back.
            }
        }
        Held.Clear();
    }

    private static IEnumerable<IHardware> All(Computer c) => c.Hardware.SelectMany(h => new[] { h }.Concat(h.SubHardware));

    private static IEnumerable<IControl> Controls(Computer c) =>
        All(c).SelectMany(h => h.Sensors).Select(s => s.Control).Where(x => x is not null);

    private static void Publish(Computer computer, LimitReasons? limits)
    {
        var line = new JsonLine("data");
        var timings = new List<(string Slot, string Text)>();
        line.Array("sensors");
        var controls = new List<(IHardware Hw, ISensor Sensor, IControl Control)>();
        foreach (IHardware hw in All(computer))
        {
            hw.Update();
            if (hw.HardwareType == HardwareType.Memory && SpdTimings(hw) is { } t)
                timings.Add((hw.Name, t));
            foreach (ISensor s in hw.Sensors)
            {
                if (s.Control is not null)
                    controls.Add((hw, s, s.Control));
                if (IsConstant(hw, s))
                    continue;
                line.Object().Text("id", s.Identifier.ToString()).Text("hw", hw.Name).Text("name", s.Name)
                    .Text("type", s.SensorType.ToString()).Number("value", s.Value).End();
            }
        }
        line.EndArray().Array("controls");
        foreach (var (hw, s, c) in controls)
        {
            line.Object().Text("id", c.Identifier.ToString()).Text("hw", hw.Name).Text("name", s.Name)
                .Number("min", c.MinSoftwareValue).Number("max", c.MaxSoftwareValue).Number("value", s.Value)
                .Bool("software", c.ControlMode == ControlMode.Software).End();
        }
        line.EndArray();
        if (limits?.Read() is { } reasons)
        {
            line.Array("limits");
            foreach (string r in reasons)
                line.Item(r);
            line.EndArray();
        }
        line.Array("timings");
        foreach (var (slot, text) in timings)
            line.Object().Text("slot", slot).Text("text", text).End();
        line.EndArray();
        Send(line);
    }

    /// Limits written in the SPD aren't readings: they would clutter the table and mislead the "maximum".
    private static bool IsConstant(IHardware hw, ISensor s) =>
        s.SensorType == SensorType.Timing
        || (hw.HardwareType == HardwareType.Memory && (s.Name.StartsWith("T") && (s.Name.Contains("Limit") || s.Name.Contains("Resolution")) || s.Name == "Capacity"));

    /// Minimum times of the SPD converted to cycles: "22-22-22-52 @ 3200 MT/s (JEDEC)".
    private static string? SpdTimings(IHardware dimm)
    {
        double? Ns(string prefix) => dimm.Sensors.FirstOrDefault(s => s.SensorType == SensorType.Timing && s.Name.StartsWith(prefix))?.Value;
        double? tck = Ns("tCKAVGmin");
        double?[] parts = { Ns("tAA"), Ns("tRCD"), Ns("tRP"), Ns("tRAS") };
        if (tck is not > 0 || parts.Any(p => p is not > 0))
            return null;
        // JEDEC rounds up with a tolerance of 2.5%.
        string clocks = string.Join("-", parts.Select(p => Math.Ceiling(p!.Value / tck.Value - 0.026).ToString("0")));
        double unit = tck.Value > 50 ? 1e6 : 1e3;
        return $"{clocks} @ {Math.Round(2 * unit / tck.Value):0} MT/s (JEDEC)";
    }

    private static void ReadCommands()
    {
        var json = new JavaScriptSerializer();
        using var input = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false));
        while (input.ReadLine() is { } line)
        {
            try
            {
                if (json.DeserializeObject(line) is Dictionary<string, object> d)
                    Inbox.Add(d);
            }
            catch (ArgumentException)
            {
                // Malformed line: skips it and keeps reading.
            }
        }
        Shutdown();
    }

    /// Covers the rare case in which the pipe stays open by inheritance after alkaline dies.
    private static void WatchParent(int pid)
    {
        try
        {
            var p = Process.GetProcessById(pid);
            new Thread(() =>
            {
                p.WaitForExit();
                Shutdown();
            }) { IsBackground = true, Name = "parent" }.Start();
        }
        catch (ArgumentException)
        {
            Shutdown();
        }
    }

    private static int _closing;

    private static void Shutdown()
    {
        if (Interlocked.Exchange(ref _closing, 1) == 1)
            return;
        Inbox.Add(null);
        // If a reading hangs, the process can't be left behind.
        Thread.Sleep(5000);
        Process.GetCurrentProcess().Kill();
    }

    private static void Send(JsonLine line)
    {
        try
        {
            _out.WriteLine(line.Finish());
            _out.Flush();
        }
        catch (IOException)
        {
            // alkaline closed the pipe; the end of stdin ends the process.
        }
    }
}
