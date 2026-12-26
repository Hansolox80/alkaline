using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Threading;

// The part of LibreHardwareMonitorLib that alkaline-sensors uses, with a single board that has a single fan. What happens
// to the fan goes to stderr with the time. The environment says how the board behaves:
//   FAKE_READ_MS  how long each reading takes
//   FAKE_BUSY_MS  how long another program keeps the bus of the board, again and again
//   FAKE_HANG     1: the first reading after an order to the fan never ends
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
        private float _speed;

        public static bool Ordered { get; private set; }

        public Identifier Identifier { get; } = new("/lpc/fake/control/0");
        public string Name => "Fan";
        public SensorType SensorType => SensorType.Control;
        public float? Value => 40;
        public IControl Control => this;
        public float MinSoftwareValue => 0;
        public float MaxSoftwareValue => 100;
        public ControlMode ControlMode { get; private set; }

        /// Like the library: only what changes is written, and the last speed goes in before the new one.
        public void SetSoftware(float value)
        {
            Ordered = true;
            if (ControlMode != ControlMode.Software)
            {
                ControlMode = ControlMode.Software;
                Write($"set {_speed}");
            }
            if (_speed != value)
            {
                _speed = value;
                Write($"set {_speed}");
            }
            // A board can fail halfway, with the fan already out of its own control.
            if (value == 13)
                throw new InvalidOperationException("the board refused the speed");
        }

        public void SetDefault()
        {
            if (ControlMode == ControlMode.Default)
                return;
            ControlMode = ControlMode.Default;
            Write("default");
        }

        /// Like the library: with the bus in use by another program for more than 10 ms, nothing happens, and nobody is told.
        public static void Write(string what)
        {
            if (!Board.Bus.WaitOne(10))
                return;
            Tell(what);
            Board.Bus.ReleaseMutex();
        }

        private static void Tell(string what) =>
            Console.Error.WriteLine(Time.Elapsed.TotalSeconds.ToString("0.0", CultureInfo.InvariantCulture) + " " + what);
    }

    internal sealed class Board : IHardware
    {
        public static readonly Mutex Bus = new(false, @"Global\Access_ISABUS.HTP.Method");

        private static int Setting(string name) => int.Parse(Environment.GetEnvironmentVariable(name) ?? "0");

        private readonly int _ms = Setting("FAKE_READ_MS");
        private readonly bool _hangs = Setting("FAKE_HANG") == 1;

        public Board()
        {
            int busy = Setting("FAKE_BUSY_MS");
            if (busy > 0)
                new Thread(() => Hog(busy)) { IsBackground = true, Name = "another program" }.Start();
        }

        /// Another monitoring program, which keeps the bus for `ms` and leaves it for a moment.
        private static void Hog(int ms)
        {
            while (true)
            {
                Bus.WaitOne();
                Thread.Sleep(ms);
                Bus.ReleaseMutex();
                Thread.Sleep(1);
            }
        }

        public Identifier Identifier { get; } = new("/lpc/fake");
        public string Name => "Fake board";
        public HardwareType HardwareType => HardwareType.SuperIO;
        public IHardware[] SubHardware { get; } = Array.Empty<IHardware>();
        public ISensor[] Sensors { get; } = { new Fan() };

        public void Update() => Thread.Sleep(_hangs && Fan.Ordered ? Timeout.Infinite : _ms);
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

        /// The library gives the original registers of the chip back here, also through the bus.
        public void Close() => Fan.Write("closed");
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
