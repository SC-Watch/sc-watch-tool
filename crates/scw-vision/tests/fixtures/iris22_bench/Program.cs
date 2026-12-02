// The reference bench for scw-vision's port of IRIS 2.2's pixel path: IRIS's
// own classes, unchanged, run on pictures; every number written so the port
// can be compared to the bit (doubles as round-trip text, tensors as raw
// floats). PORT.md says how to build and run it.
//
//   finder     <png> <windowHeight> <tau> <prefix>    the finder's head and candidates
//   readerlist <rows.txt> <prefix>                     rows read: "png inkLeft inkRight capTop lineUnit"
//   tintlist   <boxes.txt> <out.jsonl>                 RowColour: "png x y w h lineHeight"
//   frame      <png> <top> <bottom> <left> <right> <out.json>
//   frames     <frames.txt> <outdir>                   every listed frame, whole and iris scan areas
using System.Globalization;
using System.Reflection;
using System.Text;
using Iris.Core.Detection;
using Iris.Core.Overlay;
using Iris.Core.Pipeline;
using OpenCvSharp;

static class Program
{
    static string D(double v) => double.IsNaN(v) ? "null" : double.IsPositiveInfinity(v) ? "\"inf\"" : double.IsNegativeInfinity(v) ? "\"-inf\"" : v.ToString("R", CultureInfo.InvariantCulture);
    static string S(string? s) => s is null ? "null" : System.Text.Json.JsonSerializer.Serialize(s);
    static string B(bool b) => b ? "true" : "false";
    static double P(string s) => double.Parse(s, CultureInfo.InvariantCulture);

    static void WriteFloats(string path, float[] data, int count)
    {
        var bytes = new byte[count * 4];
        Buffer.BlockCopy(data, 0, bytes, 0, bytes.Length);
        File.WriteAllBytes(path, bytes);
    }

    static string Cand(FinderCandidate c)
    {
        var sb = new StringBuilder();
        sb.Append($"{{\"score\":{D(c.Score)},\"cy\":{c.CellY},\"cx\":{c.CellX},\"x\":{D(c.X)},\"y\":{D(c.Y)},\"w\":{D(c.W)},\"h\":{D(c.H)},\"sg\":{B(c.SpeedGroup)},\"rows\":{c.Rows},\"top\":{D(c.NameTop)},\"right\":{D(c.DistRight)},\"edges\":");
        if (c.RowEdges is null)
            sb.Append("null");
        else
            sb.Append('[').Append(string.Join(",", c.RowEdges.Select(r => $"{{\"l\":{D(r.Left)},\"r\":{D(r.Right)},\"cap\":{D(r.Cap)},\"lf\":{B(r.LeftFound)},\"rf\":{B(r.RightFound)}}}"))).Append(']');
        return sb.Append('}').ToString();
    }

    static string Box(PixelRect r) => $"[{D(r.X)},{D(r.Y)},{D(r.Width)},{D(r.Height)}]";

    static int Main(string[] args)
    {
        switch (args[0])
        {
            case "finder":
                return Finder(args[1], int.Parse(args[2]), P(args[3]), args[4]);
            case "readerlist":
                return ReaderList(args[1], args[2]);
            case "frame":
                return Frame(args[1], int.Parse(args[2]), int.Parse(args[3]), int.Parse(args[4]), int.Parse(args[5]), args[6]);
            case "tintlist":
                return TintList(args[1], args[2]);
            case "frames":
                return Frames(args[1], args[2]);
            default:
                Console.Error.WriteLine("modes: finder, readerlist, tintlist, frame, frames");
                return 2;
        }
    }

    // The finder on a whole image: its raw head (the 8-bit network's output)
    // and the candidates read out of it at tau.
    static int Finder(string png, int windowHeight, double tau, string prefix)
    {
        var (file, _, calibration) = ShippedModels.LoadFinder();
        using var img = Cv2.ImRead(png, ImreadModes.Color);
        using var pf = new PlateFinder(file, img.Cols, img.Rows, windowHeight, calibration);
        var found = pf.Run(img, tau);
        var quant = typeof(PlateFinder).GetField("_quant", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(pf)!;
        var head = (PixelTensor)typeof(FinderQuant).GetField("_head", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(quant)!;
        WriteFloats(prefix + ".head.bin", head.D, head.C * head.H * head.Ws);
        var json = $"{{\"quant\":{S(pf.QuantNote)},\"c\":{head.C},\"h\":{head.H},\"w\":{head.W},\"ws\":{head.Ws},\"peaks\":{pf.LastPeaks},\"cands\":[{string.Join(",", found.Select(Cand))}]}}";
        File.WriteAllText(prefix + ".json", json);
        return 0;
    }

    // Rows read by the reader: each line "png inkLeft inkRight capTop lineUnit".
    static int ReaderList(string list, string prefix)
    {
        using var reader = ShippedModels.LoadReader();
        var cache = new Dictionary<string, Mat>();
        var lines = new List<string>();
        var k = 0;
        foreach (var line in File.ReadAllLines(list))
        {
            if (line.Trim().Length == 0)
                continue;
            var f = line.Split(' ');
            if (!cache.TryGetValue(f[0], out var img))
                cache[f[0]] = img = Cv2.ImRead(f[0], ImreadModes.Color);
            double left = P(f[1]), right = P(f[2]), cap = P(f[3]), unit = P(f[4]);
            var width = reader.Base(img, left, right, cap, unit, reader.Source.Side);
            var sb = new StringBuilder($"{{\"k\":{k},\"arith\":{S(reader.Arithmetic)},\"width\":{(width is { } w ? w.ToString(CultureInfo.InvariantCulture) : "null")}");
            if (width is { } bw)
            {
                File.WriteAllBytes($"{prefix}.{k}.base.bin", reader.BaseBytes.AsSpan(0, reader.Source.BaseHeight * bw * 3).ToArray());
                var lp = reader.Forward(bw, out var steps);
                sb.Append($",\"steps\":{steps}");
                if (lp is not null)
                    WriteFloats($"{prefix}.{k}.lp.bin", lp, lp.Length);
            }

            var letters = reader.ReadLetters(img, left, right, cap, unit);
            if (letters is null)
                sb.Append(",\"letters\":null");
            else
                sb.Append($",\"letters\":{{\"text\":{S(letters.Text)},\"margins\":[{string.Join(",", letters.Margins.Select(D))}],\"o0\":[{string.Join(",", letters.O0.Select(g => $"[{g.Index},{D(g.ProbabilityO)}]"))}]}}");
            lines.Add(sb.Append('}').ToString());
            k++;
        }

        File.WriteAllLines(prefix + ".jsonl", lines);
        foreach (var m in cache.Values)
            m.Dispose();
        return 0;
    }

    // RowColour.Tint on boxes: each line "png x y w h".
    static int TintList(string list, string outPath)
    {
        var lines = new List<string>();
        var cache = new Dictionary<string, Mat>();
        foreach (var line in File.ReadAllLines(list))
        {
            if (line.Trim().Length == 0)
                continue;
            var f = line.Split(' ');
            if (!cache.TryGetValue(f[0], out var img))
                cache[f[0]] = img = Cv2.ImRead(f[0], ImreadModes.Color);
            var box = new Rect(int.Parse(f[1]), int.Parse(f[2]), int.Parse(f[3]), int.Parse(f[4]));
            var t = RowColour.Tint(img, box);
            var c = RowColour.Classify(img, box, P(f[5]));
            lines.Add(t is { } v ? $"{{\"tint\":[{D(v.B)},{D(v.G)},{D(v.R)}],\"colour\":{S(c?.ToString())}}}" : $"{{\"tint\":null,\"colour\":{S(c?.ToString())}}}");
        }

        File.WriteAllLines(outPath, lines);
        return 0;
    }

    // Every frame of a list (one PNG per line, relative to the list's folder,
    // as iris-detect/frames.txt), each with the whole screen and IRIS's own
    // scan area: <outdir>/<n>.whole.json and <n>.iris.json, n from 0.
    static int Frames(string list, string outDir)
    {
        Directory.CreateDirectory(outDir);
        var root = Path.GetDirectoryName(Path.GetFullPath(list))!;
        var n = 0;
        foreach (var line in File.ReadAllLines(list))
        {
            if (line.Trim().Length == 0)
                continue;
            var png = Path.Combine(root, line.Trim());
            Frame(png, 0, 0, 0, 0, Path.Combine(outDir, n + ".whole.json"));
            Frame(png, 15, 15, 8, 8, Path.Combine(outDir, n + ".iris.json"));
            n++;
        }

        Console.WriteLine(n + " frames");
        return 0;
    }

    // A whole frame as sc-watch reads it with IRIS 2.2: the finder over the
    // scan area, the candidates IRIS would give birth to (rows, score, inside
    // the region), each read from its birth crop by IRIS's own read path.
    static int Frame(string png, int top, int bottom, int left, int right, string outPath)
    {
        using var img = Cv2.ImRead(png, ImreadModes.Color);
        int W = img.Cols, H = img.Rows;
        var boundary = TrackingBoundary.FromPercents(top, bottom, left, right);
        if (!ScanGeometry.TryCreate(W, H, NameplateDetectorSettings.Default, boundary, out var geo))
        {
            File.WriteAllText(outPath, "{\"geometry\":null}");
            return 0;
        }

        var settings = PipelineSettings.Default.WithPixelPath();
        var (file, name, calibration) = ShippedModels.LoadFinder();
        using var scanFinder = new FinderPass(file, name, calibration);
        using var path = new PixelReadPath(new FinderPass(file, name, calibration), ShippedModels.LoadReader(), ShippedModels.ReaderName);
        var cap = geo.Capture;
        using var scan = new Mat(img, cap);
        var area = FinderArea.Of(scan.Cols, scan.Rows, shrunk: false);
        var sb = new StringBuilder();
        sb.Append($"{{\"capture\":[{cap.X},{cap.Y},{cap.Width},{cap.Height}],\"area\":[{area.X},{area.Y},{area.Width},{area.Height}]");
        if (!scanFinder.Fits(area.Width, area.Height, H))
        {
            File.WriteAllText(outPath, sb.Append(",\"fits\":false}").ToString());
            return 0;
        }

        IReadOnlyList<FinderCandidate> found;
        using (var part = scan.SubMat(new Rect(area.X, area.Y, area.Width, area.Height)))
            found = scanFinder.Run(part, H);
        var region = geo.DetectorSettings;
        double rl = cap.X + region.RegionLeft * cap.Width, rr = cap.X + region.RegionRight * cap.Width;
        double rt = cap.Y + region.RegionTop * cap.Height, rb = cap.Y + region.RegionBottom * cap.Height;
        var (scx, scy) = RegionPlanner.ScanCentre(geo, boundary, settings);
        sb.Append($",\"region\":[{D(rl)},{D(rt)},{D(rr)},{D(rb)}],\"centre\":[{D(scx)},{D(scy)}],\"cands\":[");
        var eligible = new List<(int I, FinderCandidate C, PixelRect Box)>();
        for (var i = 0; i < found.Count; i++)
        {
            var c = found[i].Offset(area.X, area.Y);
            var box = new PixelRect(c.X + cap.X, c.Y + cap.Y, c.W, c.H);
            double cx = box.X + box.Width / 2.0, cy = box.Y + box.Height / 2.0;
            var why = cx < rl || cx > rr || cy < rt || cy > rb ? "outside" : c.Rows < 1 ? "norows" : c.Score < LiveSettings.FinderBirthScoreMin ? "low" : "";
            if (why.Length == 0)
                eligible.Add((i, c, box));
            sb.Append(i > 0 ? "," : "").Append($"{{\"c\":{Cand(c.Offset(cap.X, cap.Y))},\"skip\":{S(why)}}}");
        }

        sb.Append("],\"reads\":[");
        double Dist(PixelRect b)
        {
            double dx = b.X + b.Width / 2.0 - scx, dy = b.Y + b.Height / 2.0 - scy;
            return Math.Sqrt(dx * dx + dy * dy);
        }

        var order = eligible.OrderByDescending(e => Math.Floor(e.C.Score / LiveSettings.FinderBirthScoreBand + 1e-6)).ThenBy(e => Dist(e.Box)).ThenBy(e => e.I).ToList();
        var first = true;
        var scale = H / 1440.0;
        foreach (var (i, c, box) in order)
        {
            sb.Append(first ? "" : ",");
            first = false;
            sb.Append($"{{\"i\":{i},\"box\":{Box(box)}");
            if (RegionPlanner.CropAt(box, settings.ReadMarginPx * scale, null, W, H, settings) is not { } crop)
            {
                sb.Append(",\"crop\":null}");
                continue;
            }

            using var cropImage = new Mat(img, crop).Clone();
            var item = new ReadItem(i, new CropImage(cropImage, crop, false), box, box.Height);
            var result = path.Read(item, H, settings, out var trace);
            sb.Append($",\"crop\":[{crop.X},{crop.Y},{crop.Width},{crop.Height}],\"class\":{S(result.Class.ToString())},\"reason\":{S(result.Reason)},\"name\":{S(result.Name)}");
            sb.Append($",\"o0\":[{string.Join(",", (result.O0 ?? Array.Empty<O0Glyph>()).Select(g => $"[{g.Index},{D(g.ProbabilityO)}]"))}]");
            sb.Append($",\"anchor\":{(result.Anchor is { } a ? Box(a) : "null")},\"rows\":[{string.Join(",", (result.Rows ?? Array.Empty<PixelRect>()).Select(Box))}]");
            sb.Append($",\"colour\":{S(result.Color?.ToString())},\"margin\":{D(result.MinLetterMargin)},\"margins\":[{string.Join(",", (result.LetterMargins ?? Array.Empty<double>()).Select(D))}]");
            sb.Append($",\"trace\":{{\"score\":{D(trace.Score)},\"rows\":{trace.Rows},\"frow\":{(trace.FinderRow is { } fr ? Box(fr) : "null")},\"text\":{S(trace.Text)},\"margin\":{D(trace.Margin)}");
            var d = trace.Distance;
            sb.Append($",\"dist\":{{\"ran\":{B(d.Ran)},\"pass\":{B(d.Pass)},\"text\":{S(d.Text)},\"margin\":{D(d.Margin)},\"format\":{B(d.Format)}}}}}}}");
        }

        File.WriteAllText(outPath, sb.Append("]}").ToString());
        return 0;
    }
}
