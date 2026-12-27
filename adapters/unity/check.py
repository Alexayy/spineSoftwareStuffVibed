"""Compile against an installed Unity editor and run the managed host in .NET 8."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from xml.sax.saxutils import quoteattr

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def run(*args, **opts):
    return subprocess.run(args, check=True, timeout=180, **opts)


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Pass the Unity editor's Data/Managed/UnityEngine directory")
    managed = Path(sys.argv[1]).resolve(strict=True)
    core = managed / "UnityEngine.CoreModule.dll"
    json_dll = managed / "Newtonsoft.Json.dll"
    if not core.is_file() or not json_dll.is_file():
        raise SystemExit("Expected UnityEngine.CoreModule.dll and Newtonsoft.Json.dll")
    with tempfile.TemporaryDirectory(prefix="luma-csharp-") as directory:
        tmp = Path(directory)
        project = tmp / "Actor.rigproj"
        bundle = tmp / "Bundle with spaces"
        cli = ("cargo", "run", "--locked", "--offline", "--quiet", "-p",
               "luma-automation", "--bin", "luma-cli", "--")
        run(*cli, "demo", project, cwd=ROOT)
        run(*cli, "export", project, bundle, cwd=ROOT)
        run("cargo", "build", "--offline", "--locked", "-p", "luma-bridge", cwd=ROOT)
        meta = run("cargo", "metadata", "--offline", "--locked", "--format-version", "1",
                   "--no-deps", cwd=ROOT, stdout=subprocess.PIPE)
        target = Path(json.loads(meta.stdout)["target_directory"]) / "debug"
        library = {"win32": "luma_bridge.dll", "darwin": "libluma_bridge.dylib"}.get(
            sys.platform, "libluma_bridge.so")
        shutil.copy2(target / library, tmp)
        for file in ("LumaRuntime.cs", "LumaPlayer.cs"):
            shutil.copy2(HERE / file, tmp)
        shutil.copy2(HERE / "tests/RuntimeCheck.cs.txt", tmp / "Program.cs")
        (tmp / "NuGet.Config").write_text(
            "<configuration><packageSources><clear/></packageSources></configuration>")
        (tmp / "Check.csproj").write_text(f"""
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <OutputType>Exe</OutputType>
    <UseAppHost>false</UseAppHost>
  </PropertyGroup>
  <ItemGroup>
    <Reference Include="UnityEngine.CoreModule" HintPath={quoteattr(str(core))} />
    <Reference Include="Newtonsoft.Json" HintPath={quoteattr(str(json_dll))} />
    <None Update="{library}" CopyToOutputDirectory="PreserveNewest" />
  </ItemGroup>
</Project>""", encoding="utf-8")
        env = dict(os.environ, DOTNET_CLI_HOME=str(tmp), DOTNET_CLI_TELEMETRY_OPTOUT="1",
                   DOTNET_NOLOGO="true")
        run("dotnet", "run", "--project", "Check.csproj", "--", bundle, cwd=tmp, env=env)


if __name__ == "__main__":
    main()
