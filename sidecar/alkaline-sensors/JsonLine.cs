using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Alkaline.Sensors;

/// <summary>Escritor JSON mínimo para uma mensagem em uma linha, sem dependências nem reflexão.</summary>
internal sealed class JsonLine
{
    private readonly StringBuilder _b = new(4096);
    private readonly Stack<char> _open = new();
    private bool _comma;

    public JsonLine(string type)
    {
        Open('{', '}');
        Text("type", type);
    }

    public JsonLine Text(string key, string value) => Key(key).Quote(value).Done();

    public JsonLine Bool(string key, bool value)
    {
        Key(key)._b.Append(value ? "true" : "false");
        return Done();
    }

    public JsonLine Number(string key, float? value)
    {
        Key(key);
        if (value is { } v && !float.IsNaN(v) && !float.IsInfinity(v))
            _b.Append(v.ToString("0.####", CultureInfo.InvariantCulture));
        else
            _b.Append("null");
        return Done();
    }

    public JsonLine Array(string key)
    {
        Key(key);
        return Open('[', ']');
    }

    public JsonLine Item(string value)
    {
        Separate();
        return Quote(value).Done();
    }

    public JsonLine Object()
    {
        Separate();
        return Open('{', '}');
    }

    public JsonLine End()
    {
        _b.Append(_open.Pop());
        return Done();
    }

    public JsonLine EndArray() => End();

    public string Finish()
    {
        while (_open.Count > 0)
            End();
        return _b.ToString();
    }

    private JsonLine Open(char open, char close)
    {
        _b.Append(open);
        _open.Push(close);
        _comma = false;
        return this;
    }

    private JsonLine Key(string key)
    {
        Separate();
        Quote(key)._b.Append(':');
        return this;
    }

    private void Separate()
    {
        if (_comma)
            _b.Append(',');
        _comma = false;
    }

    private JsonLine Done()
    {
        _comma = true;
        return this;
    }

    private JsonLine Quote(string s)
    {
        _b.Append('"');
        foreach (char c in s)
        {
            if (c is '"' or '\\')
                _b.Append('\\').Append(c);
            else if (c < ' ')
                _b.Append("\\u").Append(((int)c).ToString("x4"));
            else
                _b.Append(c);
        }
        _b.Append('"');
        return this;
    }
}
