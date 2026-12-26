using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Threading;

// The part of LibreHardwareMonitorLib that alkaline-sensors uses, with a single board that has a single fan. Each
// reading takes the milliseconds in FAKE_READ_MS, and what happens to the fan goes to stderr with the time.
namespace LibreHardwareMonitor.Hardware
{
    public enum HardwareType { Cpu, Memory, SuperIO }

    public enum SensorType { Temperature, Timing, Control }

    public enum ControlMode { Undefined, Software, Default }

    public sealed class Identifier
    {
        private readonly string _path;

        public Identifier(string path) => _path = path;

        public override string ToString() => _path;
    }

    public interface IControl
    {
        Identifier Identifier { get; }
        float MinSoftwareValue { get; }
        float MaxSoftwareValue { get; }
        ControlMode ControlMode { get; }
        void SetSoftware(float value);
        void SetDefault();
    }

    public interface ISensor
    {
        Identifier Identifier { get; }
        string Name { get; }
        SensorType SensorType { get; }
        float? Value { get; }
        IControl Control { get; }
    }

    public interface IHardware
    {
        Identifier Identifier { get; }
        string Name { get; }
        HardwareType HardwareType { get; }
        IHardware[] SubHardware { get; }
        ISensor[] Sensors { get; }
        void Update();
    }

    internal sealed class Fan : ISensor, IControl
    {
        private static readonly Stopwatch Time = Stopwatch.StartNew();

        public Identifier Identifier { get; } = new("/fake/fan");
        public string Name => "Fan";
        public SensorType SensorType => SensorType.Control;
        public float? Value => 40;
        public IControl Control => this;
        public float MinSoftwareValue => 0;
        public float MaxSoftwareValue => 100;
        public ControlMode ControlMode { get; private set; }

        public void SetSoftware(float value)
        {
            ControlMode = ControlMode.Software;
            Tell($"set {value}");
            // A board can fail halfway, with the fan already out of its own control.
            if (value == 13)
                throw new InvalidOperationException("the board refused the speed");
        }

        public void SetDefault()
        {
            ControlMode = ControlMode.Default;
            Tell("default");
        }

        public static void Tell(string what) =>
            Console.Error.WriteLine(Time.Elapsed.TotalSeconds.ToString("0.0", CultureInfo.InvariantCulture) + " " + what);
    }

    internal sealed class Board : IHardware
    {
        private readonly int _ms = int.Parse(Environment.GetEnvironmentVariable("FAKE_READ_MS") ?? "0");

        public Identifier Identifier { get; } = new("/fake");
        public string Name => "Fake board";
        public HardwareType HardwareType => HardwareType.SuperIO;
        public IHardware[] SubHardware { get; } = Array.Empty<IHardware>();
        public ISensor[] Sensors { get; } = { new Fan() };

        public void Update() => Thread.Sleep(_ms);
    }

    public sealed class Computer
    {
        public bool IsCpuEnabled { get; set; }
        public bool IsMotherboardEnabled { get; set; }
        public bool IsMemoryEnabled { get; set; }
        public bool IsControllerEnabled { get; set; }
        public bool IsPsuEnabled { get; set; }
        public IList<IHardware> Hardware { get; } = new List<IHardware>();

        public void Open() => Hardware.Add(new Board());

        public void Close() => Fan.Tell("closed");
    }
}

namespace LibreHardwareMonitor.PawnIo
{
    public sealed class IntelMsr
    {
        public bool ReadMsr(uint register, out ulong value)
        {
            value = 0;
            return false;
        }
    }
}
