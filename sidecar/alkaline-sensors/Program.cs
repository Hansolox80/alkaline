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
    /// How long an order waits for a bus in each turn, and how long the closing does, which has no other turn.
    private static readonly TimeSpan OrderPatience = TimeSpan.FromSeconds(1);
    private static readonly TimeSpan ClosingPatience = TimeSpan.FromSeconds(3);

    /// What was asked of a fan. It stays noted until the fan is given back.
    private sealed class Order
    {
        public Order(IControl control) => Control = control;

        public IControl Control { get; }
        /// Without a speed, the fan goes back to automatic.
        public float? Speed { get; set; }
        public TimeSpan Renewed { get; set; }
        public bool Waiting { get; set; }
    }

    private static readonly BlockingCollection<Dictionary<string, object>?> Inbox = new();
    /// Locked during the orders and the closing, because a reading that hangs is closed by another thread.
    private static readonly Dictionary<string, Order> Held = new();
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
            lock (Held)
            {
                using var buses = GiveBack(ClosingPatience);
                // This also restores the original registers of the Super I/O chip.
                computer.Close();
            }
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
                if (Inbox.Count == 0)
                    CarryOut();
                continue;
            }
            next = Clock.Elapsed + interval;
            CarryOut();
            Publish(computer, limits);
        }
    }

    /// Only notes what is asked of a fan: `CarryOut` does it.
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
                        float v = Math.Max(control.MinSoftwareValue, Math.Min(control.MaxSoftwareValue, Convert.ToSingle(cmd["value"])));
                        lock (Held)
                            Held[id] = new Order(control) { Speed = v, Renewed = Clock.Elapsed, Waiting = true };
                    }
                    break;
                case "default":
                    lock (Held)
                    {
                        if (Held.TryGetValue(id, out Order? order))
                            (order.Speed, order.Waiting) = (null, true);
                    }
                    break;
            }
        }
        catch (Exception e)
        {
            Refused(e);
        }
    }

    /// Carries out the orders to the fans, and gives back the ones that nobody renewed. What a bus in use by another
    /// program doesn't let through stays for the next turn.
    private static void CarryOut()
    {
        lock (Held)
        {
            TimeSpan limit = Clock.Elapsed - ControlLease;
            foreach (Order late in Held.Values.Where(o => o.Renewed < limit))
                (late.Speed, late.Waiting) = (null, true);
            List<string> waiting = Held.Where(h => h.Value.Waiting).Select(h => h.Key).ToList();
            if (waiting.Count == 0)
                return;
            using var buses = new Buses(waiting, OrderPatience);
            foreach (string id in waiting.Where(buses.Has))
                CarryOut(id, Held[id]);
            if (!waiting.All(buses.Has))
                Send(new JsonLine("error").Text("code", "busy"));
        }
    }

    private static void CarryOut(string id, Order order)
    {
        order.Waiting = false;
        try
        {
            if (order.Speed is { } speed)
            {
                order.Control.SetSoftware(speed);
                return;
            }
            Held.Remove(id);
            order.Control.SetDefault();
        }
        catch (Exception e)
        {
            Refused(e);
            // A board can fail halfway, with the fan already out of its own control. And the library doesn't ask for the
            // same speed twice: from automatic, the next order starts over.
            if (Held.Remove(id))
                CarryOut(id, new Order(order.Control));
        }
    }

    private static void Refused(Exception e) => Send(new JsonLine("error").Text("code", "command").Text("message", e.Message));

    /// Gives all the fans back, whether the buses come or not, and returns the buses still held.
    private static Buses GiveBack(TimeSpan patience)
    {
        var buses = new Buses(Held.Keys.Append(Buses.Board), patience);
        foreach (var (id, order) in Held.Select(h => (h.Key, h.Value)).ToList())
        {
            order.Speed = null;
            CarryOut(id, order);
        }
        return buses;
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
        // If a reading hangs, neither the process nor a fan at the last speed can be left behind. alkaline waits a little
        // longer than this.
        Thread.Sleep(4000);
        if (Monitor.TryEnter(Held, 500))
            GiveBack(TimeSpan.FromMilliseconds(500));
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
