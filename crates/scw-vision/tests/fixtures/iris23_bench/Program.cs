// The reference bench for scw-vision's port of IRIS 2.3's mining reader
// (src/signal): IRIS's own classes, unchanged, run on pictures and on
// made-up sequences; every number written so the port can be compared to
// the bit (doubles as round-trip text, canvases and drawn surfaces as SHA-1s
// of their bytes). PORT.md says how to build and run it.
//
//   looks  <list.txt> <out.jsonl> [tau]
//       (the finder's tau for the looks, IRIS's 0.5 if not given)
//       each line "png ox oy x y w h windowHeight mode [cx cy digit reach]",
//       mode search | track | find (track without reading): the png's top
//       left at (ox, oy) in the window, the capture the window's (x, y, w,
//       h); writes the finder's candidates (tau 0.05, the first 25 and the
//       count), the look, and the straightened box's SHA-1
//   boxes  <list.txt> <out.jsonl>
//       each line "png x0 y0 x1 y1 x2 y2 x3 y3": MiningBoxReader.Read
//   ink    <list.txt> <out.jsonl>
//       each line "png ox oy x y w h value x0 y0 x1 y1 x2 y2 x3 y3" (value
//       -1 for none; corners in the window) or "reset": BoxInk.Refine in
//       order on one BoxInk
//   track  <sequence.txt> <out.jsonl> <cropdir> [tau]
//       a clip (make_signal_sequence.py) through ScanWorker's search and
//       MiningWorker as the pipeline drives them: per frame the area asked
//       for, the crop (saved to cropdir), the search's look, and the lock
//       the index holds after it
//   units  <out.json>
//       made-up sequences through BoxPoseFilter, LabelPlace, HudView,
//       LabelColours, MiningLabelState, MiningLabelWarp: inputs and outputs
using System.Globalization;
using System.Reflection;
using System.Text;
using Iris.Core.Detection;
using Iris.Core.Mining;
using Iris.Core.Overlay;
using Iris.Core.Pipeline;
using OpenCvSharp;

static class Program
{
    static string D(double v) => double.IsNaN(v) ? "null" : double.IsPositiveInfinity(v) ? "\"inf\"" : double.IsNegativeInfinity(v) ? "\"-inf\"" : v.ToString("R", CultureInfo.InvariantCulture);
    static string S(string? s) => s is null ? "null" : System.Text.Json.JsonSerializer.Serialize(s);
    static string B(bool b) => b ? "true" : "false";
    static double P(string s) => double.Parse(s, CultureInfo.InvariantCulture);
    static string Pt(Point2d p) => $"[{D(p.X)},{D(p.Y)}]";
    static string Q(BoxCorners c) => $"[{Pt(c.TopLeft)},{Pt(c.TopRight)},{Pt(c.BottomRight)},{Pt(c.BottomLeft)}]";
    static string Box(PixelRect r) => $"[{D(r.X)},{D(r.Y)},{D(r.Width)},{D(r.Height)}]";
    static string C(Bgr c) => $"[{c.B},{c.G},{c.R}]";
    static BoxCorners Corners(string[] a, int at) =>
        new(new Point2d(P(a[at]), P(a[at + 1])), new Point2d(P(a[at + 2]), P(a[at + 3])), new Point2d(P(a[at + 4]), P(a[at + 5])), new Point2d(P(a[at + 6]), P(a[at + 7])));

    static string Read(SignalRead r) =>
        $"{{\"state\":\"{r.State}\",\"text\":{S(r.Text)},\"value\":{(r.Value is { } v ? v.ToString(CultureInfo.InvariantCulture) : "null")},\"corners\":{Q(r.Corners)},\"box\":{Box(r.Box)},\"digit\":{D(r.DigitHeight)},\"textColour\":{C(r.TextColour)},\"backColour\":{C(r.BackColour)},\"score\":{D(r.Score)},\"margin\":{D(r.MinMargin)},\"read\":{B(r.Read)}}}";

    static Mat Canvas(MiningBoxReader reader) =>
        (Mat)typeof(MiningBoxReader).GetField("_canvas", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(reader)!;

    // the matrix's size and the SHA-1 of its bytes, row by row
    static string Sha(Mat m)
    {
        var bytes = new byte[m.Rows * m.Cols * m.Channels()];
        var row = m.Cols * m.Channels();
        for (var y = 0; y < m.Rows; y++)
            System.Runtime.InteropServices.Marshal.Copy(m.Ptr(y), bytes, y * row, row);
        return $"{{\"size\":[{m.Cols},{m.Rows},{m.Channels()}],\"sha\":\"{Convert.ToHexString(System.Security.Cryptography.SHA1.HashData(bytes))}\"}}";
    }

    static int Main(string[] args)
    {
        switch (args[0])
        {
            case "looks":
                return Looks(args[1], args[2], args.Length > 3 ? P(args[3]) : MiningSettings.Default.FinderTau);
            case "boxes":
                return Boxes(args[1], args[2]);
            case "ink":
                return Ink(args[1], args[2]);
            case "track":
                return Track(args[1], args[2], args[3], args.Length > 4 ? P(args[4]) : MiningSettings.Default.FinderTau);
            case "units":
                return Units(args[1]);
            default:
                Console.Error.WriteLine("unknown command " + args[0]);
                return 2;
        }
    }

    static int Looks(string list, string output, double tau)
    {
        var finder = ShippedModels.LoadMiningFinder();
        var reader = new MiningBoxReader(ShippedModels.LoadMiningReader());
        using var signal = new MiningSignalReader(MiningSettings.Default with { FinderTau = tau }, finder, reader);
        var dir = Path.GetDirectoryName(Path.GetFullPath(list))!;
        var sb = new StringBuilder();
        foreach (var line in File.ReadAllLines(list))
        {
            var a = line.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (a.Length == 0)
                continue;
            using var image = Cv2.ImRead(Path.Combine(dir, a[0]), ImreadModes.Color);
            var (ox, oy) = (int.Parse(a[1]), int.Parse(a[2]));
            var rect = new Rect(int.Parse(a[3]), int.Parse(a[4]), int.Parse(a[5]), int.Parse(a[6]));
            var windowHeight = int.Parse(a[7]);
            var mode = a[8];
            using var crop = new Mat(image, new Rect(rect.X - ox, rect.Y - oy, rect.Width, rect.Height)).Clone();
            (Point2d, double, double)? expected = a.Length > 9 ? (new Point2d(P(a[9]), P(a[10])), P(a[11]), P(a[12])) : null;
            // the candidates on their own, at a low tau, so the corners of
            // many cells are compared
            using var alone = new MiningFinder(finder.File, crop.Cols, crop.Rows, windowHeight, finder.Calibration);
            var candidates = alone.Find(crop, 0.05);
            var read = mode switch
            {
                "search" => signal.Search(crop, rect, windowHeight),
                "track" => signal.Track(crop, rect, windowHeight, true, expected),
                _ => signal.Track(crop, rect, windowHeight, false, expected),
            };
            var canvas = read.Read ? Sha(Canvas(reader)) : "null";
            sb.Append($"{{\"line\":{S(line)},\"count\":{candidates.Count},\"candidates\":[");
            sb.Append(string.Join(",", candidates.Take(25).Select(c => $"{{\"score\":{D(c.Score)},\"cy\":{c.CellY},\"cx\":{c.CellX},\"corners\":{Q(c.Corners)},\"off\":{B(c.Off)}}}")));
            sb.Append($"],\"read\":{Read(read)},\"canvas\":{canvas}}}\n");
        }
        File.WriteAllText(output, sb.ToString());
        return 0;
    }

    static int Boxes(string list, string output)
    {
        using var reader = new MiningBoxReader(ShippedModels.LoadMiningReader());
        var dir = Path.GetDirectoryName(Path.GetFullPath(list))!;
        var sb = new StringBuilder();
        foreach (var line in File.ReadAllLines(list))
        {
            var a = line.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (a.Length == 0)
                continue;
            using var image = Cv2.ImRead(Path.Combine(dir, a[0]), ImreadModes.Color);
            var corners = Corners(a, 1);
            var r = reader.Read(image, corners);
            sb.Append($"{{\"line\":{S(line)},\"read\":");
            sb.Append(r is { } x
                ? $"{{\"text\":{S(x.Text)},\"margin\":{D(x.MinMargin)},\"textColour\":{C(x.TextColour)},\"backColour\":{C(x.BackColour)},\"canvas\":{Sha(Canvas(reader))}}}"
                : "null");
            sb.Append("}\n");
        }
        File.WriteAllText(output, sb.ToString());
        return 0;
    }

    static int Ink(string list, string output)
    {
        using var ink = new BoxInk(MiningSettings.Default);
        var dir = Path.GetDirectoryName(Path.GetFullPath(list))!;
        var sb = new StringBuilder();
        foreach (var line in File.ReadAllLines(list))
        {
            var a = line.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (a.Length == 0)
                continue;
            if (a[0] == "reset")
            {
                ink.Reset();
                sb.Append("{\"reset\":true}\n");
                continue;
            }
            using var image = Cv2.ImRead(Path.Combine(dir, a[0]), ImreadModes.Color);
            var (ox, oy) = (int.Parse(a[1]), int.Parse(a[2]));
            var rect = new Rect(int.Parse(a[3]), int.Parse(a[4]), int.Parse(a[5]), int.Parse(a[6]));
            using var crop = new Mat(image, new Rect(rect.X - ox, rect.Y - oy, rect.Width, rect.Height)).Clone();
            var value = int.Parse(a[7]);
            var at = ink.Refine(crop, rect, Corners(a, 8), value < 0 ? null : value);
            sb.Append($"{{\"at\":{(at is { } p ? Pt(p) : "null")}}}\n");
        }
        File.WriteAllText(output, sb.ToString());
        return 0;
    }

    sealed class Sink : IUpdateSink
    {
        public readonly List<IndexUpdate> Got = new();
        public void Submit(IReadOnlyList<IndexUpdate> updates) => Got.AddRange(updates);
    }

    static string State(MiningState? m) => m is null ? "null"
        : $"{{\"lockedMs\":{D(m.LockedMs)},\"corners\":{Q(m.Corners)},\"box\":{Box(m.SignalBox)},\"digit\":{D(m.DigitHeight)},\"textColour\":{C(m.TextColour)},\"backColour\":{C(m.BackColour)},\"value\":{(m.Value is { } v ? v.ToString(CultureInfo.InvariantCulture) : "null")},\"label\":{S(m.Label)},\"cornersMs\":{D(m.CornersMs)},\"velocity\":[{D(m.VelocityX)},{D(m.VelocityY)}],\"place\":[{D(m.PlaceX)},{D(m.PlaceY)}]}}";

    // ScanWorker.SearchMining and MiningWorker, with the index's part
    // (MarkerIndex.ApplyMining) done here: no pipeline, no threads
    static int Track(string list, string output, string cropDir, double tau)
    {
        var settings = MiningSettings.Default with { FinderTau = tau };
        var table = MiningTable.Embedded;
        using var signal = new MiningSignalReader(settings, ShippedModels.LoadMiningFinder(), new MiningBoxReader(ShippedModels.LoadMiningReader()));
        var sink = new Sink();
        var clock = new ManualMonotonicClock();
        var lines = File.ReadAllLines(list).Where(l => l.Trim().Length > 0).ToArray();
        var head = lines[0].Split(' ');
        var (ww, wh, interval, fov) = (int.Parse(head[0]), int.Parse(head[1]), P(head[2]), P(head[3]));
        using var worker = new MiningWorker(settings, signal, null, sink, clock) { GameFovDegrees = fov };
        if (!ScanGeometry.TryCreate(ww, wh, NameplateDetectorSettings.Default, out var geometry))
            throw new InvalidOperationException("geometry");
        var env = new PipelineEnvironment(geometry, null);
        var frame = (CapturedFrame)Activator.CreateInstance(typeof(CapturedFrame), BindingFlags.NonPublic | BindingFlags.Instance, null, [null], null)!;
        Directory.CreateDirectory(cropDir);
        var dir = Path.GetDirectoryName(Path.GetFullPath(list))!;
        MiningState? mining = null;
        var miningMs = double.NegativeInfinity;
        var newFrameMs = double.NegativeInfinity;
        var sb = new StringBuilder();
        using var empty = Cv2.ImRead(Path.Combine(dir, "seq_empty.png"), ImreadModes.Color);
        for (var n = 1; n < lines.Length; n++)
        {
            var a = lines[n].Split(' ');
            var ms = P(a[1]);
            using var image = a[0] == "-" ? empty.Clone() : Cv2.ImRead(Path.Combine(dir, a[0]), ImreadModes.Color);
            void Apply()
            {
                foreach (var u in sink.Got.OfType<MiningUpdate>())
                    if (u.FrameMs >= miningMs)
                    {
                        miningMs = u.FrameMs;
                        mining = u.State;
                    }
            }

            var snapshot = new IndexSnapshot { Epoch = 1, Mining = mining, NewFrameMs = newFrameMs, MedianFrameIntervalMs = interval, WindowWidth = ww, WindowHeight = wh };
            sink.Got.Clear();
            clock.NowMs = ms - 1.0;
            worker.Prepare(snapshot, env, clock.NowMs, true);
            var request = sink.Got.OfType<RequestUpdate>().Select(r => r.Spec).FirstOrDefault();
            Apply();
            string mode, look = "null";
            Rect rect;
            if (mining is null)
            {
                mode = "search";
                rect = RegionPlanner.ToWindowRect(MiningSignalReader.BoundaryArea(ww, wh, 400, 600, 300), ww, wh);
            }
            else
            {
                mode = "track";
                rect = RegionPlanner.ToWindowRect(request!.Region, ww, wh);
            }

            using var crop = new Mat(image, rect).Clone();
            var cropName = $"track_{n - 1:D3}.png";
            Cv2.ImWrite(Path.Combine(cropDir, cropName), crop);
            clock.NowMs = ms + 5.0;
            sink.Got.Clear();
            if (mining is null)
            {
                var read = signal.Search(crop, rect, wh);
                look = Read(read);
                if (read.Found)
                {
                    mining = MiningState.FromLock(read, ms, table);
                    miningMs = ms;
                }
            }
            else
            {
                var request2 = request!;
                frame.Begin(ms, ms, ww, wh);
                frame.Add(new CaptureRequest(n, PipelineGroup.Mining, RequestKind.MiningCrop, 0, request2.Region, request2.Tag, request2.MadeFromFrameMs, request2.MadeAtMs, request2.ExpiresAtMs, false, true), rect, crop);
                worker.Process(new IndexSnapshot { Epoch = 1, Mining = mining, NewFrameMs = ms, MedianFrameIntervalMs = interval, WindowWidth = ww, WindowHeight = wh }, frame);
                Apply();
            }

            newFrameMs = ms;
            var at = mining is null ? "null" : Q(Iris.Core.Pipeline.IndexModel.MiningBoxAt(mining, ms + 8.0));
            sb.Append($"{{\"frame\":{S(a[0])},\"ms\":{D(ms)},\"mode\":\"{mode}\",\"rect\":[{rect.X},{rect.Y},{rect.Width},{rect.Height}],\"crop\":{S(cropName)},\"look\":{look},\"mining\":{State(mining)},\"boxAt\":{at}}}\n");
        }

        File.WriteAllText(output, sb.ToString());
        return 0;
    }

    // ---- made-up sequences -------------------------------------------------------

    static int Units(string output)
    {
        var rng = new Random(23);
        double R(double lo, double hi) => lo + (hi - lo) * rng.NextDouble();
        var s = MiningSettings.Default;
        var cases = new List<string>();

        // a box that drifts, jumps, shrinks and stops, through the pose filter,
        // the label place, the HUD view and MiningBoxAt
        for (var run = 0; run < 4; run++)
        {
            var pose = new BoxPoseFilter(s);
            var place = new LabelPlace(s);
            var fov = new HudFov(s);
            var (ww, wh) = run % 2 == 0 ? (2560, 1440) : (1920, 1080);
            double cx = R(0.3, 0.7) * ww, cy = R(0.3, 0.7) * wh, len = R(60, 160), hgt = len * R(0.18, 0.3);
            double vx = R(-0.4, 0.4), vy = R(-0.2, 0.2);
            var ms = R(1000, 5000);
            var steps = new List<string>();
            for (var i = 0; i < 90; i++)
            {
                ms += R(6, 40);
                if (i == 30) { vx = R(-2, 2); vy = R(-1, 1); }
                if (i == 50) { vx = vy = 0; }
                if (i == 60) len *= 0.7;
                if (i == 70) ms += 400;
                var setFov = double.NaN;
                if (i == 20)
                {
                    setFov = R(60, 100);
                    fov.SetGameFov(setFov, ms);
                }
                cx += vx * 16 + R(-0.6, 0.6);
                cy += vy * 16 + R(-0.6, 0.6);
                var j = () => R(-0.4, 0.4);
                var h = hgt * len / Math.Max(1, len);
                var box = new BoxCorners(
                    new Point2d(cx - len / 2 + j(), cy - h / 2 + j()), new Point2d(cx + len / 2 + j(), cy - h / 2 + 0.03 * len + j()),
                    new Point2d(cx + len / 2 + j(), cy + h / 2 + 0.03 * len + j()), new Point2d(cx - len / 2 + j(), cy + h / 2 + j()));
                pose.Add(box, ms);
                place.Add(box.Centre, ms, wh, box.Height * MiningBoxReader.CapShare);
                var shown = fov.Shown(ms);
                var corners = pose.Corners(ww, wh, shown, ms);
                var state = new MiningState(0, corners, corners.Bounds, pose.HeldHeight * MiningBoxReader.CapShare, default, default, 1, "x", ms,
                    place.Velocity.X, place.Velocity.Y, place.Place.X, place.Place.Y);
                var now = ms + R(0, 120);
                var at = Iris.Core.Pipeline.IndexModel.MiningBoxAt(state, now);
                steps.Add($"{{\"ms\":{D(ms)},\"box\":{Q(box)},\"setFov\":{D(setFov)},\"fov\":{D(shown)},\"corners\":{Q(corners)},\"held\":{D(pose.HeldHeight)},\"settling\":{B(pose.SizeSettling)},\"place\":{Pt(place.Place)},\"velocity\":[{D(place.Velocity.X)},{D(place.Velocity.Y)}],\"fast\":{B(place.Fast)},\"now\":{D(now)},\"at\":{Q(at)}}}");
            }
            cases.Add($"{{\"kind\":\"pose\",\"window\":[{ww},{wh}],\"steps\":[{string.Join(",", steps)}]}}");
        }

        // HudView.Box over the screen
        {
            var steps = new List<string>();
            for (var i = 0; i < 60; i++)
            {
                var (ww, wh) = i % 3 == 0 ? (1920, 1080) : (2560, 1440);
                var centre = new Point2d(R(0, ww), R(0, wh));
                double length = R(20, 300), height = R(5, 60), fovDeg = R(40, 120), elevation = R(0, 40);
                var b = HudView.Box(centre, length, height, ww, wh, HudView.FocalFromFov(fovDeg, wh), elevation);
                steps.Add($"{{\"centre\":{Pt(centre)},\"length\":{D(length)},\"height\":{D(height)},\"window\":[{ww},{wh}],\"fov\":{D(fovDeg)},\"elevation\":{D(elevation)},\"box\":{(b is { } x ? Q(x) : "null")}}}");
            }
            cases.Add($"{{\"kind\":\"hud\",\"steps\":[{string.Join(",", steps)}]}}");
        }

        // colours blended and published
        for (var run = 0; run < 3; run++)
        {
            var text = new Bgr((byte)rng.Next(256), (byte)rng.Next(256), (byte)rng.Next(256));
            var back = new Bgr((byte)rng.Next(256), (byte)rng.Next(256), (byte)rng.Next(256));
            var colours = new LabelColours(s, text, back);
            var steps = new List<string>();
            var now = 0.0;
            for (var i = 0; i < 40; i++)
            {
                now += R(10, 120);
                var t = new Bgr((byte)rng.Next(256), (byte)rng.Next(256), (byte)rng.Next(256));
                var b = new Bgr((byte)rng.Next(256), (byte)rng.Next(256), (byte)rng.Next(256));
                var changed = colours.Add(t, b, now);
                steps.Add($"{{\"text\":{C(t)},\"back\":{C(b)},\"now\":{D(now)},\"changed\":{B(changed)},\"shownText\":{C(colours.Text)},\"shownBack\":{C(colours.Back)}}}");
            }
            cases.Add($"{{\"kind\":\"colours\",\"text\":{C(text)},\"back\":{C(back)},\"steps\":[{string.Join(",", steps)}]}}");
        }

        // the label's value through reads, with the embedded table
        {
            var table = MiningTable.Embedded;
            int[] known = [3170, 6340, 4270, 3400];
            for (var run = 0; run < 4; run++)
            {
                var state = new MiningLabelState(s, 0, run == 0 ? known[0] : null, run == 0 ? table.Lookup(known[0]) : null);
                var steps = new List<string>();
                var ms = 0.0;
                for (var i = 0; i < 60 && !state.Ended; i++)
                {
                    ms += R(20, 200);
                    var k = rng.NextDouble();
                    SignalRead read;
                    if (k < 0.15)
                        read = SignalRead.Nothing;
                    else if (k < 0.3)
                        read = SignalRead.Nothing with { State = SignalState.Unreadable };
                    else
                    {
                        var v = rng.NextDouble() < 0.7 ? known[rng.Next(known.Length)] : rng.Next(1, 99999);
                        read = SignalRead.Nothing with { State = SignalState.Signal, Value = v };
                    }
                    var changed = state.Apply(read, ms, table);
                    steps.Add($"{{\"state\":\"{read.State}\",\"value\":{(read.Value is { } v2 ? v2.ToString(CultureInfo.InvariantCulture) : "null")},\"ms\":{D(ms)},\"changed\":{B(changed)},\"shown\":{(state.Value is { } sv ? sv.ToString(CultureInfo.InvariantCulture) : "null")},\"label\":{S(state.Label)},\"ended\":{B(state.Ended)}}}");
                }
                cases.Add($"{{\"kind\":\"label\",\"value\":{(run == 0 ? known[0].ToString(CultureInfo.InvariantCulture) : "null")},\"steps\":[{string.Join(",", steps)}]}}");
            }
        }

        // the label's quad under a box, and its warp onto a surface
        {
            var steps = new List<string>();
            var warp = new MiningLabelWarp();
            for (var i = 0; i < 12; i++)
            {
                double cx = R(200, 800), cy = R(200, 500), len = R(60, 200), h = len * R(0.15, 0.3), tilt = R(-0.08, 0.08);
                var box = new BoxCorners(new Point2d(cx - len / 2, cy - h / 2), new Point2d(cx + len / 2, cy - h / 2 + tilt * len),
                    new Point2d(cx + len / 2 + R(-2, 2), cy + h / 2 + tilt * len), new Point2d(cx - len / 2 + R(-2, 2), cy + h / 2));
                int sw = rng.Next(30, 120), sh = rng.Next(12, 40);
                // made-up premultiplied pixels the port makes the same way
                var pixels = new byte[sw * sh * 4];
                for (var p = 0; p < pixels.Length; p++)
                    pixels[p] = (byte)((p * 131 + i * 17) % 251);
                for (var p = 0; p < pixels.Length; p += 4)
                {
                    var a = pixels[p + 3];
                    for (var c = 0; c < 3; c++)
                        pixels[p + c] = (byte)(pixels[p + c] * a / 255);
                }
                var look = new MiningLabelItem("x", h * MiningBoxReader.CapShare, default, default);
                var zoom = R(1.0, 2.0);
                var sprite = new MiningLabelSprite(look, pixels, sw, sh, R(6, 30), zoom);
                var quad = MiningLabelWarp.Place(box, sprite, s, snap: i % 2 == 0);
                var drawn = "null";
                if (quad is { } q)
                {
                    var bounds = q.Bounds;
                    double left = Math.Floor(bounds.X) - 2, top = Math.Floor(bounds.Y) - 2;
                    int w = (int)Math.Ceiling(bounds.Width) + 5, hh = (int)Math.Ceiling(bounds.Height) + 5;
                    var surface = new byte[w * 4 * hh];
                    warp.Draw(surface, w * 4, w, hh, left, top, sprite, q);
                    drawn = $"{{\"left\":{D(left)},\"top\":{D(top)},\"width\":{w},\"height\":{hh},\"sha\":\"{Convert.ToHexString(System.Security.Cryptography.SHA1.HashData(surface))}\"}}";
                }
                steps.Add($"{{\"box\":{Q(box)},\"sprite\":[{sw},{sh},{D(sprite.DigitPx)},{D(zoom)}],\"snap\":{B(i % 2 == 0)},\"quad\":{(quad is { } qq ? Q(qq) : "null")},\"drawn\":{drawn}}}");
            }
            cases.Add($"{{\"kind\":\"warp\",\"steps\":[{string.Join(",", steps)}]}}");
        }

        File.WriteAllText(output, "[\n" + string.Join(",\n", cases) + "\n]\n");
        return 0;
    }
}
