// Unity and .NET host for the native Luma evaluator. Requires Newtonsoft.Json.
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;

namespace Luma
{
    public sealed class LumaRuntime : IDisposable
    {
        public const int TicksPerSecond = 120000;
        const string Library = "luma_bridge";

        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern IntPtr luma_request_v1(byte[] input, UIntPtr length);
        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern void luma_free_v1(IntPtr response);
        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern byte luma_rgba_v1(uint handle, uint index, [Out] byte[] bytes, UIntPtr length);

        [Serializable] public class Asset { public string id, name; public int width, height; }
        [Serializable] public class Named { public string id, name; public long duration; }
        [Serializable] public class Catalog
        {
            public string rig;
            public int ticks_per_second, protocol;
            public string runtime_version;
            public Asset[] assets;
            public string[] bones;
            public Named[] clips, skins;
        }
        [Serializable] public class Draw
        {
            public string asset, slot, attachment, blend;
            public float[][] vertices, uvs;
            public int[] indices;
            public float[] color, dark;
        }
        [Serializable] public class Track { public string clip; public int track, queued; public long tick; }
        [Serializable] public class NoticeKind { public string type; public JObject payload; }
        [Serializable] public class Notice
        {
            public uint track;
            public long sequence, tick;
            public string clip;
            public NoticeKind kind;
        }
        [Serializable] public class Frame
        {
            public string error;
            public Catalog bundle;
            public uint id;
            public Draw[] draws;
            public float[][] transforms;
            public int[] inactive;
            public Dictionary<string, float[][]> hits;
            public Track[] tracks;
            public Notice[] notifications;
        }

        uint handle;
        double carry;
        public Catalog Bundle { get; }
        public Frame Pose { get; private set; }
        public event Action<Frame> Updated;

        static Frame Request(object op)
        {
            byte[] bytes = Encoding.UTF8.GetBytes(JsonConvert.SerializeObject(op, Formatting.None));
            IntPtr reply = luma_request_v1(bytes, (UIntPtr)bytes.Length);
            if (reply == IntPtr.Zero) throw new InvalidDataException("Luma request rejected or over 1 MiB");
            try
            {
                string json = Marshal.PtrToStringUTF8(reply);
                var frame = JsonConvert.DeserializeObject<Frame>(json, new JsonSerializerSettings {
                    TypeNameHandling = TypeNameHandling.None, DateParseHandling = DateParseHandling.None
                });
                if (frame == null) throw new InvalidDataException("Missing Luma frame");
                if (frame.error != null) throw new InvalidOperationException(frame.error);
                return frame;
            }
            finally { luma_free_v1(reply); }
        }

        public LumaRuntime(string path, string rig = "")
        {
            Pose = Request(new { op = "open", path = Path.GetFullPath(path), rig });
            handle = Pose.id;
            Bundle = Pose.bundle;
            if (Bundle == null || Bundle.protocol != 1 || Bundle.ticks_per_second != TicksPerSecond)
            {
                Dispose();
                throw new InvalidDataException("Incompatible Luma runtime protocol");
            }
        }

        public void Dispose()
        {
            if (handle == 0) return;
            Request(new { op = "close", id = handle });
            handle = 0;
            Updated = null;
        }

        public byte[] Pixels(int index)
        {
            var asset = Bundle.assets[index];
            byte[] data = new byte[checked(asset.width * asset.height * 4)];
            if (luma_rgba_v1(handle, (uint)index, data, (UIntPtr)data.Length) != 1)
                throw new InvalidDataException("Invalid Luma texture or closed actor");
            return data;
        }

        void Change(object op, double? nextCarry = null)
        {
            if (handle == 0) throw new ObjectDisposedException(nameof(LumaRuntime));
            Pose = Request(op);
            if (nextCarry.HasValue) carry = nextCarry.Value;
            Updated?.Invoke(Pose);
        }

        public void Play(string clip, int track = 0, bool looping = true, long fade = 0, string direction = "forward") =>
            Change(new { id = handle, op = "play", clip, track, looping, fade, direction });
        public void Enqueue(string clip, int track = 0, bool looping = false, long delay = 0, long fade = 0, string direction = "forward") =>
            Change(new { id = handle, op = "play", clip, track, looping, delay, fade, direction });
        public void Mix(int track, float alpha, bool additive = false) =>
            Change(new { id = handle, op = "mix", track, alpha, additive });
        public void Mask(int track, string[] bones = null, bool descendants = true) =>
            Change(new { id = handle, op = "mask", track, bones, descendants });
        public void Stop(int track = 0, long fade = 0) => Change(new { id = handle, op = "stop", track, fade });
        public void Hold(int track = 0) => Change(new { id = handle, op = "hold", track });
        public void Resume(int track = 0) => Change(new { id = handle, op = "resume", track });
        public void Seek(int track, long tick) => Change(new { id = handle, op = "seek", track, tick });
        public void Speed(int track, float speed) => Change(new { id = handle, op = "speed", track, speed });
        public void Skins(params string[] skins) => Change(new { id = handle, op = "skins", skins });
        public void ResetPhysics() => Change(new { id = handle, op = "reset_physics" });
        public void Target(string bone, float x, float y) =>
            Change(new { id = handle, op = "target", bone, point = new[] { x, y } });
        public void Control(string bone, float x, float y, float rotation = 0, float scaleX = 1, float scaleY = 1, float shearX = 0, float shearY = 0) =>
            Change(new { id = handle, op = "control", bone, transform = new {
                x, y, rotation, scale_x = scaleX, scale_y = scaleY, shear_x = shearX, shear_y = shearY } });
        public void ClearControl(string bone) => Change(new { id = handle, op = "control", bone });
        public void Advance(double seconds)
        {
            double total = seconds * TicksPerSecond + carry;
            if (!(seconds >= 0 && total <= 9007199254740991d)) throw new ArgumentOutOfRangeException(nameof(seconds));
            long ticks = (long)total;
            Change(new { id = handle, op = "advance", ticks }, total - ticks);
        }
    }
}
