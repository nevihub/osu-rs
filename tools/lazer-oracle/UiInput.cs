using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json;
using osu.Framework.Input.Handlers;
using osu.Framework.Input.StateChanges;
using osu.Framework.Platform;
using osuTK;
using osuTK.Input;

namespace LazerOracle
{
    /// <summary>
    /// The input handler of a scripted ui-tree run. It is the only input handler of the host (the OS input is not read at all), so everything
    /// the script injects goes through osu-framework's own input path: handler -> UserInputManager (the host's root input manager) ->
    /// the key binding containers and the drawables, exactly as an SDL mouse or keyboard handler would deliver it. This is what
    /// <c>ManualInputManager</c> (osu.Framework.Testing.Input) does for lazer's test scenes, one level lower: it enqueues the same
    /// <see cref="IInput"/> objects (<c>MousePositionAbsoluteInput</c>, <c>MouseButtonInput</c>, <c>KeyboardKeyInput</c>, <c>MouseScrollRelativeInput</c>)
    /// on a handler, but into a nested manager. Here the handler sits in the real root manager, so the game's own global key bindings,
    /// cursor container and tooltip container (OsuGameBase) stay in the path.
    /// </summary>
    internal sealed class ScriptedInputHandler : InputHandler
    {
        public override bool Initialize(GameHost host) => base.Initialize(host);

        public override bool IsActive => true;

        public void Enqueue(IInput input) => PendingInputs.Enqueue(input);
    }

    /// <summary>One entry of an input script (format: reference/golden/SCHEMA.md, "ui-tree input script").</summary>
    public sealed class ScriptEvent
    {
        public double T;
        public string Type = "";
        public double? X, Y;
        public string? Button;      // mouse_down / mouse_up / click: left | right | middle | button1 | button2
        public string? Key;         // key_down / key_up / key: osuTK.Input.Key name
        public double? Dx, Dy;      // scroll
        public bool Precise;        // scroll
        public string? Text;        // text
        public int SelStart;        // ime_composition: the IME selection start (in characters)
        public int SelLength;       // ime_composition: the IME selection length (in characters)
        public double Ms;           // sleep: wall-clock milliseconds the host thread waits (lets an async load, such as the carousel's filter, finish before the next frame)
        public double? SeekTo;      // seek: the host-relative time (ms since t=0) the stepped clock jumps to
        public string? ToType;      // move: the centre of the nth present drawable of this class (or a base class)
        public int Nth;
        public double OffX, OffY;
        public string? Note;
        public string Raw = "";
    }

    public sealed class InputScript
    {
        public string Path = "";
        public string RawText = "";
        public List<ScriptEvent> Events = new List<ScriptEvent>();
        private static readonly CultureInfo inv = CultureInfo.InvariantCulture;

        public static readonly string[] TYPES = { "move", "mouse_down", "mouse_up", "click", "key_down", "key_up", "key", "scroll", "text", "sleep", "ime_composition", "ime_result", "seek" };

        public static InputScript Load(string path)
        {
            string text = File.ReadAllText(path);
            using var doc = JsonDocument.Parse(text, new JsonDocumentOptions { CommentHandling = JsonCommentHandling.Skip, AllowTrailingCommas = true });
            var script = new InputScript { Path = path, RawText = text };

            if (!doc.RootElement.TryGetProperty("events", out var events) || events.ValueKind != JsonValueKind.Array)
                throw new ArgumentException($"input script {path}: needs an \"events\" array.");

            int i = 0;

            foreach (var e in events.EnumerateArray())
            {
                var ev = new ScriptEvent { Raw = JsonSerializer.Serialize(e) };
                ev.T = e.GetProperty("t").GetDouble();
                ev.Type = e.GetProperty("type").GetString() ?? "";

                if (!TYPES.Contains(ev.Type))
                    throw new ArgumentException($"input script {path}: event {i}: unknown type \"{ev.Type}\". Types: {string.Join(", ", TYPES)}.");

                if (e.TryGetProperty("x", out var x)) ev.X = x.GetDouble();
                if (e.TryGetProperty("y", out var y)) ev.Y = y.GetDouble();
                if (e.TryGetProperty("button", out var b)) ev.Button = b.GetString();
                if (e.TryGetProperty("key", out var k)) ev.Key = k.GetString();
                if (e.TryGetProperty("dx", out var dx)) ev.Dx = dx.GetDouble();
                if (e.TryGetProperty("dy", out var dy)) ev.Dy = dy.GetDouble();
                if (e.TryGetProperty("precise", out var p)) ev.Precise = p.GetBoolean();
                if (e.TryGetProperty("text", out var tx)) ev.Text = tx.GetString();
                if (e.TryGetProperty("sel_start", out var ss)) ev.SelStart = ss.GetInt32();
                if (e.TryGetProperty("sel_length", out var sl)) ev.SelLength = sl.GetInt32();
                if (e.TryGetProperty("ms", out var ms)) ev.Ms = ms.GetDouble();
                if (e.TryGetProperty("seek_to", out var sto)) ev.SeekTo = sto.GetDouble();
                if (e.TryGetProperty("to", out var to)) ev.ToType = to.GetString();
                if (e.TryGetProperty("nth", out var nth)) ev.Nth = nth.GetInt32();
                if (e.TryGetProperty("offset", out var off)) { ev.OffX = off[0].GetDouble(); ev.OffY = off[1].GetDouble(); }
                if (e.TryGetProperty("note", out var note)) ev.Note = note.GetString();

                bool needsKey = ev.Type is "key_down" or "key_up" or "key";
                bool needsButton = ev.Type is "mouse_down" or "mouse_up" or "click";

                if (needsKey && ev.Key == null) throw new ArgumentException($"input script {path}: event {i} ({ev.Type}) needs \"key\".");
                if (needsKey) parseKey(ev.Key!, path, i);
                if (needsButton) parseButton(ev.Button ?? "left", path, i);
                if (ev.Type == "move" && ev.ToType == null && (ev.X == null || ev.Y == null)) throw new ArgumentException($"input script {path}: event {i} (move) needs x and y, or \"to\".");
                if (ev.Type == "sleep" && ev.Ms <= 0) throw new ArgumentException($"input script {path}: event {i} (sleep) needs \"ms\" above 0.");
                if (ev.Type == "seek" && ev.SeekTo == null) throw new ArgumentException($"input script {path}: event {i} (seek) needs \"seek_to\" (the host-relative time in ms the clock jumps to).");
                if (ev.Type == "scroll" && ev.Dx == null && ev.Dy == null) throw new ArgumentException($"input script {path}: event {i} (scroll) needs dx or dy.");
                if (ev.Type == "text" && string.IsNullOrEmpty(ev.Text)) throw new ArgumentException($"input script {path}: event {i} (text) needs \"text\".");
                // an empty composition text is the IME cancel: present but empty is fine, absent is not
                if (ev.Type == "ime_composition" && ev.Text == null) throw new ArgumentException($"input script {path}: event {i} (ime_composition) needs \"text\" (may be empty).");
                if (ev.Type == "ime_result" && string.IsNullOrEmpty(ev.Text)) throw new ArgumentException($"input script {path}: event {i} (ime_result) needs \"text\".");

                script.Events.Add(ev);
                i++;
            }

            // stable: events with the same t keep the order of the file
            script.Events = script.Events.Select((e, n) => (e, n)).OrderBy(t => t.e.T).ThenBy(t => t.n).Select(t => t.e).ToList();
            return script;
        }

        private static Key parseKey(string name, string path, int index)
        {
            if (Enum.TryParse(name, true, out Key key) && key != Key.Unknown)
                return key;

            throw new ArgumentException($"input script {path}: event {index}: unknown key \"{name}\" (osuTK.Input.Key names, e.g. Escape, Enter, Up, Down, Left, Right, PageDown, A).");
        }

        private static MouseButton parseButton(string name, string path, int index)
        {
            return name.ToLowerInvariant() switch
            {
                "left" => MouseButton.Left,
                "right" => MouseButton.Right,
                "middle" => MouseButton.Middle,
                "button1" => MouseButton.Button1,
                "button2" => MouseButton.Button2,
                _ => throw new ArgumentException($"input script {path}: event {index}: unknown button \"{name}\" (left, right, middle, button1, button2)."),
            };
        }

        public static Key KeyOf(ScriptEvent e) => parseKey(e.Key!, "", 0);

        public static MouseButton ButtonOf(ScriptEvent e) => parseButton(e.Button ?? "left", "", 0);

        /// <summary>The inputs of one event, in the order the framework should see them.</summary>
        public static IEnumerable<IInput> InputsOf(ScriptEvent e, Vector2 position)
        {
            switch (e.Type)
            {
                case "move":
                    yield return new MousePositionAbsoluteInput { Position = position };
                    break;

                case "mouse_down":
                    yield return new MouseButtonInput(ButtonOf(e), true);
                    break;

                case "mouse_up":
                    yield return new MouseButtonInput(ButtonOf(e), false);
                    break;

                case "click":
                    yield return new MouseButtonInput(ButtonOf(e), true);
                    yield return new MouseButtonInput(ButtonOf(e), false);
                    break;

                case "key_down":
                    yield return new KeyboardKeyInput(KeyOf(e), true);
                    break;

                case "key_up":
                    yield return new KeyboardKeyInput(KeyOf(e), false);
                    break;

                case "key":
                    yield return new KeyboardKeyInput(KeyOf(e), true);
                    yield return new KeyboardKeyInput(KeyOf(e), false);
                    break;

                case "scroll":
                    yield return new MouseScrollRelativeInput { Delta = new Vector2((float)(e.Dx ?? 0), (float)(e.Dy ?? 0)), IsPrecise = e.Precise };
                    break;
            }
        }
    }
}
