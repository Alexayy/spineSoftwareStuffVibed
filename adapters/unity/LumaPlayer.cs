using System;
using System.Collections.Generic;
using System.IO;
using UnityEngine;
using UnityEngine.Rendering;

namespace Luma
{
    // One actor, one native playhead. Keep generated meshes in attachment order.
    [DisallowMultipleComponent]
    public sealed class LumaPlayer : MonoBehaviour
    {
        [Tooltip("Unpacked bundle directory relative to StreamingAssets. Empty disables auto-load.")]
        public string bundleDirectory = "";
        public string rig = "";
        public string initialClip = "";
        [Min(0.001f)] public float pixelsPerUnit = 100;
        public int sortingOrder;
        public string sortingLayer = "Default";
        public Shader shader;
        public bool playing = true;

        public LumaRuntime Runtime { get; private set; }
        public event Action<LumaRuntime.Notice> PlaybackNotice;

        readonly Dictionary<string, Texture2D> textures = new Dictionary<string, Texture2D>();
        readonly List<Batch> batches = new List<Batch>();

        sealed class Batch
        {
            public Mesh mesh;
            public Material material;
            public MeshRenderer renderer;
            public readonly List<Vector3> vertices = new List<Vector3>();
            public readonly List<Vector2> uvs = new List<Vector2>();
        }

        void Start()
        {
            if (Runtime == null && !string.IsNullOrEmpty(bundleDirectory))
                Load(Path.Combine(Application.streamingAssetsPath, bundleDirectory));
        }

        public void Load(string path)
        {
            if (!(pixelsPerUnit > 0)) throw new ArgumentOutOfRangeException(nameof(pixelsPerUnit));
            if (shader == null) shader = Shader.Find("Luma/Attachment");
            if (shader == null) throw new InvalidOperationException("Assign the Luma attachment shader");
            var next = new LumaRuntime(path, rig);
            var loaded = new Dictionary<string, Texture2D>();
            try
            {
                for (int i = 0; i < next.Bundle.assets.Length; ++i)
                {
                    var a = next.Bundle.assets[i];
                    var texture = new Texture2D(a.width, a.height, TextureFormat.RGBA32, false) {
                        name = a.name, filterMode = FilterMode.Point, wrapMode = TextureWrapMode.Clamp
                    };
                    loaded.Add(a.id, texture);
                    // Rust's first row and UV origin are both at the top, so no V flip.
                    texture.LoadRawTextureData(next.Pixels(i));
                    texture.Apply(false, true);
                }
                if (!string.IsNullOrEmpty(initialClip)) next.Play(initialClip);
            }
            catch
            {
                next.Dispose();
                foreach (var texture in loaded.Values) Destroy(texture);
                throw;
            }

            Close();
            Runtime = next;
            foreach (var item in loaded) textures.Add(item.Key, item.Value);
            Runtime.Updated += RenderPose;
            RenderPose(Runtime.Pose);
        }

        void Update()
        {
            if (!playing || Runtime == null) return;
            try { Runtime.Advance(Time.deltaTime); }
            catch (Exception error) { playing = false; Debug.LogException(error, this); }
        }

        Batch CreateBatch(int index)
        {
            var part = new GameObject("Luma attachment " + index) { layer = gameObject.layer };
            part.transform.SetParent(transform, false);
            var mesh = new Mesh { name = part.name, indexFormat = IndexFormat.UInt32 };
            mesh.MarkDynamic();
            part.AddComponent<MeshFilter>().sharedMesh = mesh;
            var renderer = part.AddComponent<MeshRenderer>();
            renderer.shadowCastingMode = ShadowCastingMode.Off;
            renderer.receiveShadows = false;
            var material = new Material(shader);
            renderer.sharedMaterial = material;
            return new Batch { mesh = mesh, renderer = renderer, material = material };
        }

        static Color Tint(float[] c) => c == null ? Color.clear : new Color(c[0], c[1], c[2], c[3]);

        void RenderPose(LumaRuntime.Frame pose)
        {
            while (batches.Count < pose.draws.Length) batches.Add(CreateBatch(batches.Count));
            for (int i = 0; i < batches.Count; ++i)
            {
                var batch = batches[i];
                batch.renderer.enabled = i < pose.draws.Length;
                if (!batch.renderer.enabled) continue;
                batch.renderer.sortingLayerName = sortingLayer;
                batch.renderer.sortingOrder = sortingOrder + i;
                var draw = pose.draws[i];
                batch.vertices.Clear();
                batch.uvs.Clear();
                foreach (var v in draw.vertices) batch.vertices.Add(new Vector3(v[0], v[1], 0) / pixelsPerUnit);
                foreach (var uv in draw.uvs) batch.uvs.Add(new Vector2(uv[0], uv[1]));
                var mesh = batch.mesh;
                mesh.Clear();
                mesh.SetVertices(batch.vertices);
                mesh.SetUVs(0, batch.uvs);
                mesh.SetTriangles(draw.indices, 0, true);
                var m = batch.material;
                m.mainTexture = textures[draw.asset];
                m.SetVector("_Tint", Tint(draw.color));
                m.SetVector("_Dark", Tint(draw.dark));
                m.SetInt("_Src", (int)(draw.blend == "multiply" ? BlendMode.DstColor : BlendMode.One));
                m.SetInt("_Dst", (int)(draw.blend == "add" ? BlendMode.One :
                    draw.blend == "screen" ? BlendMode.OneMinusSrcColor : BlendMode.OneMinusSrcAlpha));
            }
            foreach (var notice in pose.notifications) PlaybackNotice?.Invoke(notice);
        }

        // Relative to this component, with translation in Unity units.
        public bool TrySocket(string bone, out Matrix4x4 matrix)
        {
            matrix = Matrix4x4.identity;
            if (Runtime == null) return false;
            int i = Array.IndexOf(Runtime.Bundle.bones, bone);
            if (i < 0 || Array.IndexOf(Runtime.Pose.inactive, i) >= 0) return false;
            float[] m = Runtime.Pose.transforms[i];
            matrix.m00 = m[0]; matrix.m10 = m[1]; matrix.m01 = m[2]; matrix.m11 = m[3];
            matrix.m03 = m[4] / pixelsPerUnit; matrix.m13 = m[5] / pixelsPerUnit;
            return true;
        }

        public void TargetWorld(string bone, Vector3 world)
        {
            var point = transform.InverseTransformPoint(world) * pixelsPerUnit;
            Runtime.Target(bone, point.x, point.y);
        }

        public IEnumerable<string> HitTest(Vector3 world)
        {
            if (Runtime == null) yield break;
            var point = transform.InverseTransformPoint(world) * pixelsPerUnit;
            foreach (var item in Runtime.Pose.hits)
            {
                var points = item.Value;
                bool inside = false;
                for (int i = 0, j = points.Length - 1; i < points.Length; j = i++)
                {
                    float[] a = points[i], b = points[j];
                    if ((a[1] > point.y) != (b[1] > point.y) &&
                        point.x < (b[0] - a[0]) * (point.y - a[1]) / (b[1] - a[1]) + a[0])
                        inside = !inside;
                }
                if (inside) yield return item.Key;
            }
        }

        public void Close()
        {
            Runtime?.Dispose();
            Runtime = null;
            foreach (var b in batches)
            {
                b.renderer.enabled = false;
                Destroy(b.renderer.gameObject);
                Destroy(b.mesh);
                Destroy(b.material);
            }
            batches.Clear();
            foreach (var texture in textures.Values) Destroy(texture);
            textures.Clear();
        }

        void OnDestroy() => Close();
    }
}
