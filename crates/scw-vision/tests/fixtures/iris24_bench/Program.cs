// The reference bench for scw-vision's port of IRIS 2.4's mining reader
// (src/signal): IRIS's own classes, unchanged, run on pictures and on
// made-up sequences; every number written so the port can be compared to
// the bit (doubles and floats as round-trip text, crops as SHA-1s of their
// bytes). PORT.md says how to build and run it.
//
//   looks  <list.txt> <out.jsonl> [tau]
//       (the finder's tau for the looks, IRIS's 0.15 if not given)
//       each line "png ox oy x y w h windowWidth windowHeight fov mode
//       [cx cy digit reach]", fov "nan" for IRIS's default, mode search |
//       track | find (track without reading): the png's top left at (ox,
//       oy) in the window, the capture the window's (x, y, w, h); writes
//       the finder's symbols and number ends (tau 0.05, the first 25 of
//       each and the counts), the look - MiningSignalReader.Search with
//       IRIS's number of candidates and its lock rule, or Track - and the
//       last number crop read, as a SHA-1
//   crops  <list.txt> <out.jsonl>
//       each line "png ox oy x y w h windowWidth windowHeight fov pcx pcy
//       pw ph ex ey": a symbol (centre, width, height) and its number's end
//       in the capture's pixels; NumberCrop.Plan and Cut, the reader's
//       network on the crop (its logits' SHA-1, and with IRISBENCH_LOGITS=1
//       every logit), its tokens and number, and
//       MiningBoxReader.Colours
//   ink    <list.txt> <out.jsonl>
//       BoxInk.Refine runs, as the 2.3 bench's ink mode ("reset", or "png
//       ox oy x y w h value corners...")
//   track  <sequence.txt> <out.jsonl> <cropdir> [tau [trackHz readHz]]
//       a clip through ScanWorker's search and MiningWorker as the
//       pipeline drives them: per frame the area asked for, the crop
//       (saved to cropdir), the search's look, the worker's trace line
//       (without its timings), and the lock the index holds after it
//   units  <out.json>
//       made-up cases through BoxPoseFilter, LabelPlace, HudFov,
//       IndexModel.MiningBoxAt, HudView, NumberCrop.Plan, NumberEnd,
//       PinBox, MiningSignalReader.Choose and Pick, MiningBoxReader's token
//       rules, MiningLabelState, LabelFreeze, LabelColours, MiningLabelWarp
//       and TrackingSchedule: inputs and outputs
using System.Globalization;
using System.Reflection;
using System.Runtime.Intrinsics.X86;
using System.Text;
using Iris.Core;
using Iris.Core.Detection;
using Iris.Core.Mining;
using Iris.Core.Overlay;
using Iris.Core.Pipeline;
using OpenCvSharp;

static class Program
{
    static string D(double v) => double.IsNaN(v) ? "null" : double.IsPositiveInfinity(v) ? "\"inf\"" : double.IsNegativeInfinity(v) ? "\"-inf\"" : v.ToString("R", CultureInfo.InvariantCulture);
    static string Fl(float v) => float.IsNaN(v) ? "null" : v.ToString("R", CultureInfo.InvariantCulture);
    static string S(string? s) => s is null ? "null" : System.Text.Json.JsonSerializer.Serialize(s);
    static string B(bool b) => b ? "true" : "false";
    static double P(string s) => s == "nan" ? double.NaN : double.Parse(s, CultureInfo.InvariantCulture);
    static string Pt(Point2d p) => $"[{D(p.X)},{D(p.Y)}]";
    static string Q(BoxCorners c) => $"[{Pt(c.TopLeft)},{Pt(c.TopRight)},{Pt(c.BottomRight)},{Pt(c.BottomLeft)}]";
    static string Box(PixelRect r) => $"[{D(r.X)},{D(r.Y)},{D(r.Width)},{D(r.Height)}]";
    static string C(Bgr c) => $"[{c.B},{c.G},{c.R}]";
    static string Pin(MiningPin p) => $"[{D(p.Centre.X)},{D(p.Centre.Y)},{D(p.Width)},{D(p.Height)}]";
    static string I(int? v) => v is { } x ? x.ToString(CultureInfo.InvariantCulture) : "null";
    static BoxCorners Corners(string[] a, int at) =>
        new(new Point2d(P(a[at]), P(a[at + 1])), new Point2d(P(a[at + 2]), P(a[at + 3])), new Point2d(P(a[at + 4]), P(a[at + 5])), new Point2d(P(a[at + 6]), P(a[at + 7])));

    static string Read(SignalRead r) =>
        $"{{\"state\":\"{r.State}\",\"text\":{S(r.Text)},\"value\":{I(r.Value)},\"corners\":{Q(r.Corners)},\"box\":{Box(r.Box)},\"digit\":{D(r.DigitHeight)},\"textColour\":{C(r.TextColour)},\"backColour\":{C(r.BackColour)},\"score\":{D(r.Score)},\"margin\":{D(r.MinMargin)},\"read\":{B(r.Read)},\"pin\":{Pin(r.Pin)},\"hasNumber\":{D(r.HasNumber)},\"end\":{S(r.End)},\"readArea\":{Box(r.ReadArea)}}}";

    static string Search(MiningSearch s) =>
        $"{{\"read\":{Read(s.Read)},\"locked\":{B(s.Locked)},\"rank\":{s.Rank},\"candidates\":{s.Candidates},\"others\":[{string.Join(",", s.Others.Select(o => $"{{\"rank\":{o.Rank},\"read\":{Read(o.Read)}}}"))}]}}";

    static string Candidate(MiningCandidate c) =>
        $"{{\"score\":{D(c.Score)},\"cy\":{c.CellY},\"cx\":{c.CellX},\"pin\":{Pin(c.Pin)},\"kind\":\"{c.Kind}\",\"hasNumber\":{D(c.HasNumber)},\"end\":{Pt(c.End)}}}";

    static string End(MiningEndPeak e) => $"{{\"score\":{D(e.Score)},\"cy\":{e.CellY},\"cx\":{e.CellX},\"at\":{Pt(e.At)}}}";

    static string Find(MiningFind f) =>
        $"{{\"count\":{f.Candidates.Count},\"candidates\":[{string.Join(",", f.Candidates.Take(25).Select(Candidate))}],\"endCount\":{f.Ends.Count},\"ends\":[{string.Join(",", f.Ends.Take(25).Select(End))}]}}";

    static object Field(object o, string name) =>
        o.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(o)!;

    static Mat? LastCrop(MiningSignalReader signal) =>
        Field(signal, "_reader") is MiningBoxReader reader ? (Mat)Field(reader, "_crop") : null;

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
            case "crops":
                return Crops(args[1], args[2]);
            case "ink":
                return Ink(args[1], args[2]);
            case "track":
                return Track(args[1], args[2], args[3], args.Length > 4 ? P(args[4]) : MiningSettings.Default.FinderTau,
                    args.Length > 6 ? P(args[5]) : MiningSettings.Default.TrackNormalHz, args.Length > 6 ? P(args[6]) : MiningSettings.Default.ReadNormalHz);
            case "units":
                return Units(args[1]);
            default:
                Console.Error.WriteLine("unknown command " + args[0]);
                return 2;
        }
    }

    static (Mat Crop, Rect Rect, int Ww, int Wh, double Fov) Cut(string dir, string[] a)
    {
        using var image = Cv2.ImRead(Path.Combine(dir, a[0]), ImreadModes.Color);
        var (ox, oy) = (int.Parse(a[1]), int.Parse(a[2]));
        var rect = new Rect(int.Parse(a[3]), int.Parse(a[4]), int.Parse(a[5]), int.Parse(a[6]));
        var crop = new Mat(image, new Rect(rect.X - ox, rect.Y - oy, rect.Width, rect.Height)).Clone();
        return (crop, rect, int.Parse(a[7]), int.Parse(a[8]), P(a[9]));
    }

    static int Looks(string list, string output, double tau)
    {
        var settings = MiningSettings.Default with { FinderTau = tau };
        var finder = ShippedModels.LoadMiningFinder();
        var table = MiningTable.Embedded;
        using var signal = new MiningSignalReader(settings, finder, ShippedModels.LoadMiningReader());
        var dir = Path.GetDirectoryName(Path.GetFullPath(list))!;
        var sb = new StringBuilder();
        foreach (var line in File.ReadAllLines(list))
        {
            var a = line.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (a.Length == 0)
                continue;
            var (crop, rect, ww, wh, fov) = Cut(dir, a);
            using var _ = crop;
            var mode = a[10];
            (Point2d, double, double)? expected = a.Length > 11 ? (new Point2d(P(a[11]), P(a[12])), P(a[13]), P(a[14])) : null;
            signal.GameFovDegrees = fov;
            // the finder's symbols and ends on their own, at a low tau, so
            // the heads of many cells are compared
            var halvings = MiningFinder.Halvings(wh, settings.HalveFromHeight);
            var pad = mode == "search" ? MiningSignalReader.SearchPad(crop.Rows, wh, settings) : 0;
            string found = "null";
            if (MiningFinder.Fits(crop.Cols, crop.Rows, halvings))
            {
                using var alone = new MiningFinder(finder.File, crop.Cols, crop.Rows, halvings, pad, finder.Calibration);
                found = Find(alone.Find(crop, 0.05, 0.05));
            }

            string look;
            SignalRead last;
            if (mode == "search")
            {
                var top = settings.SearchReads(MiningSignalReader.AreaShare(rect, ww, wh));
                var search = signal.Search(crop, rect, ww, wh, top, r => MiningLabelState.IsNumber(r, table));
                look = Search(search);
                last = search.Locked || search.Others.Count == 0 ? search.Read : search.Others[^1].Read;
            }
            else
            {
                last = signal.Track(crop, rect, ww, wh, mode == "track", expected);
                look = Read(last);
            }

            var cropSha = last.Read && LastCrop(signal) is { } m ? Sha(m) : "null";
            sb.Append($"{{\"line\":{S(line)},\"find\":{found},\"look\":{look},\"crop\":{cropSha}}}\n");
        }

        File.WriteAllText(output, sb.ToString());
        return 0;
    }

    static int Crops(string list, string output)
    {
        var settings = MiningSettings.Default;
        var (file, calibration) = ShippedModels.LoadMiningReaderParts();
        var net = new MiningReaderQuant(file, calibration.Clips, Avx2.IsSupported);
        var dir = Path.GetDirectoryName(Path.GetFullPath(list))!;
        var sb = new StringBuilder();
        foreach (var line in File.ReadAllLines(list))
        {
            var a = line.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (a.Length == 0)
                continue;
            var (crop, rect, ww, wh, fov) = Cut(dir, a);
            using var _ = crop;
            var pin = new MiningPin(new Point2d(P(a[10]), P(a[11])), P(a[12]), P(a[13]));
            var end = new Point2d(P(a[14]), P(a[15]));
            sb.Append($"{{\"line\":{S(line)}");
            var colours = MiningBoxReader.Colours(crop, pin, end, PinBox.Box(pin, settings));
            sb.Append($",\"colours\":[{C(colours.Text)},{C(colours.Back)}]");
            var plan = NumberCrop.Plan(pin, end, new Point2d(rect.X, rect.Y), ww, wh, double.IsNaN(fov) ? settings.DefaultFovDegrees : fov, settings.HudElevationDegrees);
            if (plan is null)
            {
                sb.Append(",\"plan\":null}\n");
                continue;
            }

            sb.Append($",\"plan\":{Plan(plan, crop.Cols, crop.Rows)}");
            using var native = new Mat();
            using var into = new Mat();
            if (!plan.Cut(crop, native, into))
            {
                sb.Append(",\"cut\":null}\n");
                continue;
            }

            sb.Append($",\"cut\":{Sha(into)}");
            var (w, h, ch) = (into.Cols, into.Rows, into.Channels());
            var pixels = new byte[w * h * ch];
            for (var y = 0; y < h; y++)
                System.Runtime.InteropServices.Marshal.Copy(into.Ptr(y), pixels, y * w * ch, w * ch);
            var logits = net.Run(pixels, ch, w, h, plan.StartX, plan.LineY, plan.DigitHeight);
            if (logits is null)
            {
                sb.Append(",\"logits\":null}\n");
                continue;
            }

            // the logits, class by class, as little-endian floats: their
            // SHA-1, and (IRISBENCH_LOGITS=1) every one
            var values = new List<string>();
            var raw = new byte[logits.C * logits.W * 4];
            for (var k = 0; k < logits.C; k++)
                for (var t = 0; t < logits.W; t++)
                {
                    values.Add(Fl(logits.At(k, 0, t)));
                    BitConverter.TryWriteBytes(raw.AsSpan((k * logits.W + t) * 4), logits.At(k, 0, t));
                }
            var tokens = MiningBoxReader.Tokens(logits);
            var number = MiningBoxReader.Number(tokens);
            var value = number is { } n ? MiningBoxReader.Value(n.Text, n.MinMargin, settings.PixelMinMarginNats, settings.MaxDigits) : null;
            sb.Append($",\"steps\":{logits.W},\"classes\":{logits.C},\"logitsSha\":\"{Convert.ToHexString(System.Security.Cryptography.SHA1.HashData(raw))}\"");
            if (Environment.GetEnvironmentVariable("IRISBENCH_LOGITS") == "1")
                sb.Append($",\"logits\":[{string.Join(",", values)}]");
            sb.Append($",\"tokens\":[{string.Join(",", tokens.Select(t => $"[{t.Class},{D(t.Margin)}]"))}],\"text\":{S(MiningBoxReader.TokenText(tokens))}");
            sb.Append($",\"number\":{(number is { } nn ? $"[{S(nn.Text)},{D(nn.MinMargin)}]" : "null")},\"value\":{I(value)}}}\n");
        }

        File.WriteAllText(output, sb.ToString());
        return 0;
    }

    // BoxInk, unchanged since 2.3, on the pictures the boxes are drawn in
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

    static string Plan(NumberCrop p, int width, int height) =>
        $"{{\"straightened\":{B(p.Straightened)},\"turn\":{D(p.Turn)},\"slant\":{D(p.Slant)},\"start\":{D(p.Start)},\"end\":{D(p.End)},\"line\":{D(p.Line)},\"digit\":{D(p.Digit)},\"edges\":[{p.Left},{p.Top},{p.Right},{p.Bottom}],\"size\":[{p.Width},{p.Height}],\"startX\":{D(p.StartX)},\"lineY\":{D(p.LineY)},\"digitHeight\":{D(p.DigitHeight)},\"band\":[{string.Join(",", p.Band().Select(Pt))}],\"inside\":{B(p.BandInside(width, height))},\"inPicture\":{Pt(p.InPicture(p.Start + 3.0, p.Line - 2.0))},\"toPicture\":{ToPicture(p)}}}";

    static string ToPicture(NumberCrop p) =>
        typeof(NumberCrop).GetProperty("ToPicture", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(p) is double[] m ? "[" + string.Join(",", m.Select(D)) + "]" : "null";

    sealed class Sink : IUpdateSink
    {
        public readonly List<IndexUpdate> Got = new();
        public void Submit(IReadOnlyList<IndexUpdate> updates) => Got.AddRange(updates);
    }

    sealed class Lines : ITraceSink
    {
        public readonly List<string> Got = new();
        public bool Enabled => true;
        public bool Takes(string thread, string ev) => thread == "mng" && ev == "read";
        public void Write(string line) => Got.Add(line);
    }

    static string State(MiningState? m) => m is null ? "null"
        : $"{{\"lockedMs\":{D(m.LockedMs)},\"corners\":{Q(m.Corners)},\"box\":{Box(m.SignalBox)},\"digit\":{D(m.DigitHeight)},\"textColour\":{C(m.TextColour)},\"backColour\":{C(m.BackColour)},\"value\":{I(m.Value)},\"label\":{S(m.Label)},\"cornersMs\":{D(m.CornersMs)},\"velocity\":[{D(m.VelocityX)},{D(m.VelocityY)}],\"place\":[{D(m.PlaceX)},{D(m.PlaceY)}]}}";

    // ScanWorker.SearchMining and MiningWorker, with the index's part
    // (MarkerIndex.ApplyMining) done here: no pipeline, no threads
    static int Track(string list, string output, string cropDir, double tau, double trackHz, double readHz)
    {
        var settings = MiningSettings.Default with { FinderTau = tau };
        var table = MiningTable.Embedded;
        using var signal = new MiningSignalReader(settings, ShippedModels.LoadMiningFinder(), ShippedModels.LoadMiningReader());
        var sink = new Sink();
        var trace = new Lines();
        var clock = new ManualMonotonicClock();
        var lines = File.ReadAllLines(list).Where(l => l.Trim().Length > 0).ToArray();
        var head = lines[0].Split(' ');
        var (ww, wh, interval, fov) = (int.Parse(head[0]), int.Parse(head[1]), P(head[2]), P(head[3]));
        var boundary = head.Length > 6 ? (int.Parse(head[4]), int.Parse(head[5]), int.Parse(head[6])) : (400, 600, 440);
        using var worker = new MiningWorker(settings, signal, null, sink, clock) { GameFovDegrees = fov, TrackMaxHz = trackHz, ReadHz = readHz, Trace = trace };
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
        using var empty = File.Exists(Path.Combine(dir, "seq_empty.png")) ? Cv2.ImRead(Path.Combine(dir, "seq_empty.png"), ImreadModes.Color) : new Mat(wh, ww, MatType.CV_8UC3, Scalar.All(0));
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
            string mode, look = "null", traced = "null";
            Rect rect;
            if (mining is null)
            {
                mode = "search";
                rect = RegionPlanner.ToWindowRect(MiningSignalReader.BoundaryArea(ww, wh, boundary.Item1, boundary.Item2, boundary.Item3), ww, wh);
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
            trace.Got.Clear();
            if (mining is null)
            {
                // ScanWorker.SearchMining
                signal.GameFovDegrees = fov;
                var top = settings.SearchReads(MiningSignalReader.AreaShare(rect, ww, wh));
                var search = signal.Search(crop, rect, ww, wh, top, found => MiningLabelState.IsNumber(found, table));
                look = Search(search);
                if (search.Read.Found && search.Locked)
                {
                    mining = MiningState.FromLock(search.Read, ms, table);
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
                if (trace.Got.Count > 0)
                {
                    // the worker's trace line without its timings
                    var line = System.Text.Json.Nodes.JsonNode.Parse(trace.Got[^1])!.AsObject();
                    foreach (var timing in new[] { "ms", "fndMs", "rdMs" })
                        line.Remove(timing);
                    traced = line.ToJsonString();
                }
            }

            newFrameMs = ms;
            var at = mining is null ? "null" : Q(IndexModel.MiningBoxAt(mining, ms + 8.0));
            sb.Append($"{{\"frame\":{S(a[0])},\"ms\":{D(ms)},\"mode\":\"{mode}\",\"rect\":[{rect.X},{rect.Y},{rect.Width},{rect.Height}],\"crop\":{S(cropName)},\"look\":{look},\"trace\":{traced},\"mining\":{State(mining)},\"boxAt\":{at}}}\n");
        }

        File.WriteAllText(output, sb.ToString());
        return 0;
    }

    // ---- made-up cases ------------------------------------------------------------

    static int Units(string output)
    {
        var rng = new Random(24);
        double R(double lo, double hi) => lo + (hi - lo) * rng.NextDouble();
        var s = MiningSettings.Default;
        var cases = new List<string>();

        // a box that drifts, jumps, shrinks and stops, through the pose
        // filter, the label place (stopped now and then, as MiningWorker does
        // when the label freezes), the HUD view and MiningBoxAt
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
            for (var i = 0; i < 100; i++)
            {
                ms += R(6, 40);
                if (i == 30) { vx = R(-2, 2); vy = R(-1, 1); }
                if (i == 50) { vx = vy = 0; }
                if (i == 60) len *= 0.7;
                if (i == 70) ms += 400;
                if (i == 85) { vx = R(-1.5, 1.5); vy = R(-0.5, 0.5); }
                if (i == 100) { vx = vy = 0; }
                var setFov = double.NaN;
                if (i == 20)
                {
                    setFov = R(60, 100);
                    fov.SetGameFov(setFov, ms);
                }
                var jump = i == 40 || i == 90 ? R(10, 40) : 0.0;
                cx += vx * 16 + R(-0.6, 0.6) + jump;
                cy += vy * 16 + R(-0.6, 0.6);
                var j = () => R(-0.4, 0.4);
                var h = hgt * len / Math.Max(1, len);
                var box = new BoxCorners(
                    new Point2d(cx - len / 2 + j(), cy - h / 2 + j()), new Point2d(cx + len / 2 + j(), cy - h / 2 + 0.03 * len + j()),
                    new Point2d(cx + len / 2 + j(), cy + h / 2 + 0.03 * len + j()), new Point2d(cx - len / 2 + j(), cy + h / 2 + j()));
                var stop = rng.NextDouble() < 0.08;
                var stopAt = new Point2d(double.NaN, double.NaN);
                if (stop)
                {
                    stopAt = new Point2d(cx + R(-3, 3), cy + R(-3, 3));
                    place.Stop(stopAt);
                }
                else
                {
                    pose.Add(box, ms);
                    place.Add(box.Centre, ms, wh, box.Height * MiningBoxReader.CapShare);
                }
                var shown = fov.Shown(ms);
                var corners = pose.Corners(ww, wh, shown, ms);
                var state = new MiningState(0, corners, corners.Bounds, pose.HeldHeight * MiningBoxReader.CapShare, default, default, 1, "x", ms,
                    place.Velocity.X, place.Velocity.Y, place.Place.X, place.Place.Y);
                var now = ms + R(0, 120);
                var at = IndexModel.MiningBoxAt(state, now);
                var placeAt = IndexModel.MiningPlaceAt(state, now);
                steps.Add($"{{\"ms\":{D(ms)},\"box\":{Q(box)},\"stop\":{(stop ? Pt(stopAt) : "null")},\"setFov\":{D(setFov)},\"fov\":{D(shown)},\"corners\":{Q(corners)},\"turn\":{D(corners.TurnDegrees)},\"held\":{D(pose.HeldHeight)},\"settling\":{B(pose.SizeSettling)},\"place\":{Pt(place.Place)},\"velocity\":[{D(place.Velocity.X)},{D(place.Velocity.Y)}],\"stage\":\"{place.Stage}\",\"now\":{D(now)},\"at\":{Q(at)},\"placeAt\":[{D(placeAt.X)},{D(placeAt.Y)}]}}");
            }
            cases.Add($"{{\"kind\":\"pose\",\"window\":[{ww},{wh}],\"steps\":[{string.Join(",", steps)}]}}");
        }

        // HudView over the screen: the box, the row's direction, its turn and
        // slant, and the straightening transform
        {
            var steps = new List<string>();
            for (var i = 0; i < 80; i++)
            {
                var (ww, wh) = i % 3 == 0 ? (1920, 1080) : i % 3 == 1 ? (2560, 1440) : (5120, 1440);
                var centre = new Point2d(R(0, ww), R(0, wh));
                double length = R(20, 300), height = R(5, 60), fovDeg = R(40, 120), elevation = i % 4 == 0 ? 18.25 : R(0, 40);
                var focal = HudView.FocalFromFov(fovDeg, wh);
                var b = HudView.Box(centre, length, height, ww, wh, focal, elevation);
                var row = HudView.RowDirection(centre, ww, wh, focal, elevation);
                var ts = HudView.TurnSlant(centre, ww, wh, focal, elevation);
                var m = HudView.Rectify(centre, ww, wh, focal, elevation);
                steps.Add($"{{\"centre\":{Pt(centre)},\"length\":{D(length)},\"height\":{D(height)},\"window\":[{ww},{wh}],\"fov\":{D(fovDeg)},\"elevation\":{D(elevation)},\"box\":{(b is { } x ? Q(x) : "null")},\"row\":{Pt(row)},\"turnSlant\":{(ts is { } t ? $"[{D(t.Turn)},{D(t.Slant)}]" : "null")},\"rectify\":{(m is { } mm ? "[" + string.Join(",", mm.Select(D)) + "]" : "null")}}}");
            }
            cases.Add($"{{\"kind\":\"hud\",\"steps\":[{string.Join(",", steps)}]}}");
        }

        // NumberCrop.Plan on made-up symbols and ends, across the screen
        // (straightened where the HUD turns or slants enough)
        {
            var steps = new List<string>();
            for (var i = 0; i < 120; i++)
            {
                var (ww, wh) = i % 3 == 0 ? (1920, 1080) : i % 3 == 1 ? (2560, 1440) : (5120, 1440);
                var origin = i % 2 == 0
                    ? new Point2d(ww / 2 - 200 + rng.Next(-150, 150), wh / 2 - 150 + rng.Next(-120, 120))
                    : new Point2d(rng.Next(0, ww - 400), rng.Next(0, wh - 300));
                var ph = i % 17 == 0 ? R(0.5, 3) : R(6, 40);
                var pin = new MiningPin(new Point2d(R(10, 390), R(10, 290)), ph * R(0.8, 1.2), ph);
                var end = new Point2d(pin.Centre.X + ph * R(-1, 8), pin.Centre.Y + ph * R(-0.5, 0.5));
                var fovDeg = i % 5 == 0 ? double.NaN : R(50, 120);
                var plan = NumberCrop.Plan(pin, end, origin, ww, wh, double.IsNaN(fovDeg) ? s.DefaultFovDegrees : fovDeg, s.HudElevationDegrees);
                var size = (w: rng.Next(200, 500), h: rng.Next(100, 400));
                steps.Add($"{{\"pin\":{Pin(pin)},\"end\":{Pt(end)},\"origin\":{Pt(origin)},\"window\":[{ww},{wh}],\"fov\":{D(fovDeg)},\"area\":[{size.w},{size.h}],\"plan\":{(plan is { } p ? Plan(p, size.w, size.h) : "null")}}}");
            }
            cases.Add($"{{\"kind\":\"plans\",\"steps\":[{string.Join(",", steps)}]}}");
        }

        // NumberEnd.Of: a symbol, the finder's other symbols and the end
        // keypoints round it, along a row
        {
            var steps = new List<string>();
            for (var i = 0; i < 100; i++)
            {
                var h = R(8, 30);
                var symbol = new MiningCandidate(R(0.2, 1), 0, 0, new MiningPin(new Point2d(R(100, 300), R(100, 200)), h * R(0.8, 1.2), h), SignalKind.Pin, R(0, 1),
                    new Point2d(R(100, 500), R(80, 220)));
                var angle = R(-0.3, 0.3);
                var row = new Point2d(Math.Cos(angle), Math.Sin(angle));
                var others = new List<MiningCandidate> { symbol };
                for (var k = rng.Next(0, 4); k > 0; k--)
                {
                    var along = R(-2, 10) * h;
                    var across = R(-1, 1) * h;
                    var at = new Point2d(symbol.Pin.Centre.X + along * row.X - across * row.Y, symbol.Pin.Centre.Y + along * row.Y + across * row.X);
                    others.Add(new MiningCandidate(R(0, 1), 0, 0, new MiningPin(at, h * R(0.5, 1.5), h), (SignalKind)rng.Next(0, 4)));
                }
                var ends = new List<MiningEndPeak>();
                for (var k = rng.Next(0, 6); k > 0; k--)
                {
                    var along = R(-1, 10) * h;
                    var across = R(-0.8, 0.8) * h;
                    ends.Add(new MiningEndPeak(R(0, 0.4), 0, 0,
                        new Point2d(symbol.Pin.Centre.X + along * row.X - across * row.Y, symbol.Pin.Centre.Y + along * row.Y + across * row.X)));
                }
                var find = new MiningFind(others, ends);
                var (endAt, source) = NumberEnd.Of(symbol, find, row, s.FinderTau, s.EndTau, s.EndSecondTau);
                steps.Add($"{{\"symbol\":{Candidate(symbol)},\"row\":{Pt(row)},\"others\":[{string.Join(",", others.Select(Candidate))}],\"ends\":[{string.Join(",", ends.Select(End))}],\"at\":{Pt(endAt)},\"source\":\"{source}\"}}");
            }
            cases.Add($"{{\"kind\":\"ends\",\"steps\":[{string.Join(",", steps)}]}}");
        }

        // PinBox, Choose and Pick: made-up candidates, each look made up from
        // the candidate, and IRIS's lock rule
        {
            var steps = new List<string>();
            var table = MiningTable.Embedded;
            int[] known = [3170, 6340, 4270, 3400, 120, 9000];
            for (var i = 0; i < 80; i++)
            {
                var wh = i % 2 == 0 ? 1440 : 1080;
                var cands = new List<MiningCandidate>();
                for (var k = rng.Next(0, 6); k > 0; k--)
                {
                    var h = R(1, 30);
                    cands.Add(new MiningCandidate(R(0.1, 1), rng.Next(0, 40), rng.Next(0, 40), new MiningPin(new Point2d(R(0, 600), R(0, 300)), h * R(0.8, 1.2), h),
                        (SignalKind)(rng.NextDouble() < 0.7 ? 0 : rng.Next(1, 4)), R(0, 1), new Point2d(R(0, 600), R(0, 300))));
                }
                cands.Sort((a, b) => b.Score.CompareTo(a.Score));
                var minDigit = s.MinDigitPx * wh / 1440.0;
                var top = rng.Next(0, 4);
                var outcomes = new Dictionary<MiningCandidate, int?>();
                foreach (var c in cands)
                    outcomes[c] = rng.NextDouble() < 0.5 ? known[rng.Next(known.Length)] : null;
                SignalRead Look(MiningCandidate c)
                {
                    var box = PinBox.Box(c.Pin, s);
                    var v = outcomes[c];
                    return SignalRead.Nothing with
                    {
                        State = v is null ? SignalState.Unreadable : SignalState.Signal, Value = v, Text = v?.ToString(CultureInfo.InvariantCulture) ?? "", Corners = box,
                        Box = box.Bounds, DigitHeight = PinBox.DigitHeight(c.Pin, s), Score = c.Score, Pin = c.Pin, HasNumber = c.HasNumber, Read = true,
                    };
                }
                var pick = MiningSignalReader.Pick(cands, s, minDigit, top, Look, r => MiningLabelState.IsNumber(r, table));
                (Point2d, double, double)? expected = i % 3 == 0 ? null : (new Point2d(R(0, 600), R(0, 300)), R(2, 20), R(20, 300));
                var origin = new Point2d(R(0, 100), R(0, 100));
                var chosen = MiningSignalReader.Choose(cands, s, minDigit, origin, expected);
                var boxes = string.Join(",", cands.Select(c => $"[{Q(PinBox.Box(c.Pin, s))},{D(PinBox.DigitHeight(c.Pin, s))}]"));
                steps.Add($"{{\"windowHeight\":{wh},\"top\":{top},\"candidates\":[{string.Join(",", cands.Select(Candidate))}],\"values\":[{string.Join(",", cands.Select(c => I(outcomes[c])))}],\"boxes\":[{boxes}],\"pick\":{Search(pick)},\"origin\":{Pt(origin)},\"expected\":{(expected is { } e ? $"[{D(e.Item1.X)},{D(e.Item1.Y)},{D(e.Item2)},{D(e.Item3)}]" : "null")},\"chosen\":{(chosen is { } ch ? cands.IndexOf(ch).ToString(CultureInfo.InvariantCulture) : "null")}}}");
            }
            cases.Add($"{{\"kind\":\"pick\",\"steps\":[{string.Join(",", steps)}]}}");
        }

        // the reader's tokens made into text and a number
        {
            var steps = new List<string>();
            for (var i = 0; i < 150; i++)
            {
                var tokens = new List<SignalToken>();
                for (var k = rng.Next(0, 10); k > 0; k--)
                {
                    var r = rng.NextDouble();
                    var cls = r < 0.6 ? rng.Next(1, 11) : r < 0.75 ? 11 : r < 0.9 ? 12 : rng.Next(13, 16);
                    tokens.Add(new SignalToken(cls, R(0, 6)));
                }
                if (i % 4 == 0)
                    tokens.Insert(rng.Next(0, tokens.Count + 1), new SignalToken(12, R(0, 6)));
                var text = MiningBoxReader.TokenText(tokens);
                var number = MiningBoxReader.Number(tokens);
                var value = number is { } n ? MiningBoxReader.Value(n.Text, n.MinMargin, s.PixelMinMarginNats, s.MaxDigits) : null;
                steps.Add($"{{\"tokens\":[{string.Join(",", tokens.Select(t => $"[{t.Class},{D(t.Margin)}]"))}],\"text\":{S(text)},\"number\":{(number is { } nn ? $"[{S(nn.Text)},{D(nn.MinMargin)}]" : "null")},\"value\":{I(value)},\"numberDigits\":{S(MiningBoxReader.NumberDigits(text))}}}");
            }
            cases.Add($"{{\"kind\":\"tokens\",\"steps\":[{string.Join(",", steps)}]}}");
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

        // the label's value through reads, with the embedded table, and the
        // freeze beside it
        {
            var table = MiningTable.Embedded;
            int[] known = [3170, 6340, 4270, 3400, 150, 2000];
            for (var run = 0; run < 6; run++)
            {
                var state = new MiningLabelState(s, 0, run == 0 ? known[0] : null, run == 0 ? table.Lookup(known[0]) : null);
                var freeze = new LabelFreeze(s);
                freeze.Start(0);
                var steps = new List<string>();
                var ms = 0.0;
                for (var i = 0; i < 80 && !state.Ended; i++)
                {
                    ms += R(10, 200);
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
                    var number = MiningLabelState.IsNumber(read, table);
                    var frozen = freeze.Look(ms, read.Found, number, state.LastNumberMs);
                    steps.Add($"{{\"state\":\"{read.State}\",\"value\":{I(read.Value)},\"ms\":{D(ms)},\"changed\":{B(changed)},\"shown\":{I(state.Value)},\"label\":{S(state.Label)},\"ended\":{B(state.Ended)},\"isNumber\":{B(number)},\"lastNumberMs\":{D(state.LastNumberMs)},\"frozen\":{B(frozen)}}}");
                }
                cases.Add($"{{\"kind\":\"label\",\"value\":{(run == 0 ? known[0].ToString(CultureInfo.InvariantCulture) : "null")},\"steps\":[{string.Join(",", steps)}]}}");
            }
        }

        // TrackingSchedule: frames offered at a cap, and a read schedule taken
        // only when a read ran
        {
            var steps = new List<string>();
            var offer = new TrackingSchedule();
            var reads = new TrackingSchedule();
            var ms = R(0, 1000);
            for (var i = 0; i < 200; i++)
            {
                ms += i % 50 == 49 ? R(100, 400) : R(2, 30);
                var cap = i < 100 ? 40.0 : 90.0;
                var offered = offer.Offer(ms, cap);
                var due = reads.Due(ms, 20.0);
                var took = due && rng.NextDouble() < 0.8;
                if (took)
                    reads.Take(ms, 20.0);
                if (i == 150)
                {
                    offer.Reset();
                    reads.Reset();
                }
                steps.Add($"{{\"ms\":{D(ms)},\"cap\":{D(cap)},\"offered\":{B(offered)},\"due\":{B(due)},\"took\":{B(took)},\"reset\":{B(i == 150)}}}");
            }
            cases.Add($"{{\"kind\":\"schedule\",\"steps\":[{string.Join(",", steps)}]}}");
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
