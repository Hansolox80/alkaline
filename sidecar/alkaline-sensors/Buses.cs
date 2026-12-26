using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;

namespace Alkaline.Sensors;

/// <summary>
/// The buses that the monitoring programs of a PC share, held while a fan is changed. The library waits a moment for the
/// bus and, if another program is using it, does nothing and tells nobody: a fan could stay at the last speed for good, or
/// at 0%, which goes in right before the first speed. A mutex lets its own thread in again, so what is held here is
/// always free for the library.
/// </summary>
internal sealed class Buses : IDisposable
{
    /// Start of the identifiers of what is on the motherboard's own chip.
    public const string Board = "/lpc/";

    private static readonly string[] OfTheBoard = { @"Global\Access_ISABUS.HTP.Method" };
    private static readonly string[] OfTheRest = { @"Global\RazerReadWriteGuardMutex", @"Global\Access_USB_Sensors" };

    private readonly List<Mutex> _held = new();
    private readonly HashSet<string> _missing = new();

    /// Waits up to `patience` for all that these fans need.
    public Buses(IEnumerable<string> fans, TimeSpan patience)
    {
        var clock = Stopwatch.StartNew();
        foreach (string name in fans.SelectMany(Names).Distinct())
        {
            TimeSpan left = patience - clock.Elapsed;
            if (!Take(name, left > TimeSpan.Zero ? left : TimeSpan.Zero))
                _missing.Add(name);
        }
    }

    /// Whether an order to this fan gets through.
    public bool Has(string fan) => !Names(fan).Any(_missing.Contains);

    public void Dispose()
    {
        foreach (Mutex bus in _held)
        {
            bus.ReleaseMutex();
            bus.Dispose();
        }
    }

    private static string[] Names(string fan) => fan.StartsWith(Board, StringComparison.Ordinal) ? OfTheBoard : OfTheRest;

    private bool Take(string name, TimeSpan patience)
    {
        // The library makes them all. Without one, or without the right to use it, it goes on, and so does this.
        if (Find(name) is not { } bus)
            return true;
        bool taken;
        try
        {
            taken = bus.WaitOne(patience);
        }
        catch (AbandonedMutexException)
        {
            // Its owner ended without leaving it, and now it's ours.
            taken = true;
        }
        if (taken)
            _held.Add(bus);
        else
            bus.Dispose();
        return taken;
    }

    private static Mutex? Find(string name)
    {
        try
        {
            return Mutex.TryOpenExisting(name, out Mutex bus) ? bus : null;
        }
        catch (Exception e) when (e is UnauthorizedAccessException or IOException)
        {
            return null;
        }
    }
}
