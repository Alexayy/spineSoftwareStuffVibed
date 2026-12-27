# Unity runtime

The C# component plays a Luma runtime bundle using the same Rust evaluator as the editor. It creates one dynamic mesh per visible attachment in slot order, updates geometry on each pose and reuses materials and textures. A separate native actor backs each component. The adapter uses a desktop native plugin and reads ordinary filesystem paths.

## Install in a Unity project

1. Export a runtime bundle from Studio. Keep the whole directory under `Assets/StreamingAssets/Beacon`. A quick example with the packaged CLI is `luma-cli export Workspace/Beacon.rigproj Beacon`.
2. Copy `adapters/unity/LumaRuntime.cs`, `LumaPlayer.cs` and `LumaAttachment.shader` together into `Assets/Luma`. Include Unity's Newtonsoft Json package (`com.unity.nuget.newtonsoft-json`) in the project.
3. Copy the matching native library from `adapters/godot` into `Assets/Plugins/x86_64`. Use `luma_bridge.dll` on Windows x64 or `libluma_bridge.so` on Linux x64. Restrict each plugin to its platform and architecture in Unity. The same binary serves both engines. Source builds use `cargo build --locked --release -p luma-bridge` and the library in `target/release`.
4. Add **Luma Player** to a GameObject in front of an orthographic camera. Set **Bundle Directory** to `Beacon`, **Initial Clip** to `Walk`, and assign **LumaAttachment** to the shader field so a build retains it. Leave **Rig** empty for the first rig. Pixels per unit defaults to 100.
5. Enter Play mode. Set sorting layer and order to place the attachments in the scene. Reserve one consecutive sorting position per visible attachment.

## Control a character

For explicit initialization, leave **Bundle Directory** and **Initial Clip** blank. In this example a second component drives the same player. Replace the goal name with the authored target bone of a real IK chain. The Beacon demo can play and layer Wave without a target assigned.

```csharp
using System.IO;
using Luma;
using UnityEngine;

[RequireComponent(typeof(LumaPlayer))]
public class ActorController : MonoBehaviour
{
    public Transform goal;
    LumaPlayer actor;

    void Start()
    {
        actor = GetComponent<LumaPlayer>();
        actor.PlaybackNotice += n => {
            if (n.kind.type == "authored") Debug.Log(n.kind.payload["name"]);
        };
        actor.Load(Path.Combine(Application.streamingAssetsPath, "Beacon"));
        actor.Runtime.Play("Walk");
        actor.Runtime.Play("Wave", track: 1);
        actor.Runtime.Mask(1, new[] { "arm right" });
        actor.Runtime.Mix(1, 0.7f);
        actor.Runtime.Skins("Lagoon");
    }

    void LateUpdate()
    {
        if (goal) actor.TargetWorld("Hand goal", goal.position);
    }
}
```

`TrySocket("head", out var socket)` returns a matrix relative to the actor. Multiply by `actor.transform.localToWorldMatrix` for world space. `HitTest(worldPoint)` returns hit attachment UUIDs. Inactive bones produce no socket. Use `Runtime.ClearControl(name)` to hand a bone back to the clip. The player disposes the actor on destruction. When using a standalone `LumaRuntime`, wrap it in `using`.

## Playback conventions

- `Advance(seconds)` carries fractional ticks between calls. Disable `playing` for manual stepping. All integer times in Seek, Play, Stop and Enqueue are ticks at 120,000 per second. Set `fade: 24000` for a 200 ms transition.
- Use `Play` on an existing track to crossfade or `Enqueue` to schedule playback. Directions are `forward`, `reverse` and `reverse_with_events`. Hold/Resume suspend a track. Speed adjusts its clock. Mask takes bone names or UUIDs and includes descendants by default. Passing null clears the mask.
- `Control` sets a complete parent-relative transform in rig pixels and degrees. `Target` pins a bone origin to a rig-space point. `TargetWorld` converts Unity world coordinates first. The rig's authored constraints solve after these controls. Skins takes a stack of names or UUIDs. Calling it without arguments restores the base appearance.
- The shader uses premultiplied output and fixed hardware blending for normal, add, multiply and screen. Color space and partially transparent destinations can differ from the reference renderer. Test on the intended render pipeline, especially when using a transparent render target. Networking, WebGL, mobile packaging and IL2CPP stripping are unverified. Notifications carry audio cue metadata for a game-side audio system.

## Verify the integration

With .NET 8, cached Cargo dependencies and a local Unity installation, run the following from the source tree. Pass the directory containing both UnityEngine.CoreModule.dll and Newtonsoft.Json.dll.

```sh
python3 adapters/unity/check.py /path/to/Editor/Data/Managed/UnityEngine
```

The check compiles both C# files against those assemblies and runs the managed runtime with an exported demo in an isolated temporary directory. It checks pixel transfer, events, multiple actors, tracks, crossfades, masks, procedural controls, rollback and disposal. A rendered scene and shader compilation still require Unity Play mode.

## Native host API

`adapters/luma_bridge.h` defines the versioned C calls. Send a UTF-8 JSON object to `luma_request_v1`. Free each non-null reply using `luma_free_v1`. Start with `{"op":"open","path":"/absolute/Beacon"}`. The reply includes the integer actor ID, bone list, clips, assets, skins and initial pose. Supply that ID for every subsequent request, including `{"op":"close","id":1}` when finished. Handle an `error` string in place of a pose. The C# methods in `LumaRuntime.cs` show all request shapes. Read original RGBA bytes once via `luma_rgba_v1`. Geometry uses top-left UVs and a positive Y-up world. Each request is capped at 1 MiB, each encoded pose at 64 MiB. Use trusted game assets and serialize lifecycle actions for each actor.
