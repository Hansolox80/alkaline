using System;
using System.Collections.Generic;
using System.Linq;
using LibreHardwareMonitor.Hardware;
using LibreHardwareMonitor.PawnIo;

namespace Alkaline.Sensors;

/// <summary>Motivos de redução de clock em CPUs Intel, lidos dos registradores de limite.</summary>
internal sealed class LimitReasons
{
    private const uint PackageThermStatus = 0x1B1;
    private const uint PerfLimitReasons = 0x64F;

    private readonly IntelMsr _msr;

    private LimitReasons(IntelMsr msr) => _msr = msr;

    public static LimitReasons? TryCreate(Computer computer)
    {
        if (computer.Hardware.All(h => h.HardwareType != HardwareType.Cpu || !h.Identifier.ToString().Contains("intelcpu")))
            return null;
        try
        {
            var msr = new IntelMsr();
            return msr.ReadMsr(PackageThermStatus, out ulong _) ? new LimitReasons(msr) : null;
        }
        catch (Exception)
        {
            return null;
        }
    }

    /// Só os bits de estado atual (16 inferiores); os superiores são histórico e ficariam presos em 1.
    public IReadOnlyList<string>? Read()
    {
        if (!_msr.ReadMsr(PackageThermStatus, out ulong therm))
            return null;
        var found = new SortedSet<string>();
        if ((therm & 1) != 0)
            found.Add("thermal");
        if ((therm & (1 << 10)) != 0)
            found.Add("power");
        if (_msr.ReadMsr(PerfLimitReasons, out ulong r))
        {
            if ((r & 0b10_0011) != 0) // PROCHOT, térmico, média térmica
                found.Add("thermal");
            if ((r & (1 << 6)) != 0)
                found.Add("vrm");
            if ((r & (1 << 7)) != 0)
                found.Add("current");
            if ((r & 0b1100_0000_0000) != 0) // PL1, PL2
                found.Add("power");
        }
        return found.ToList();
    }
}
