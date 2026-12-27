// Each invocation writes one straight RGBA8 pixel. A tile's triangle list is
// ordered exactly like the evaluated pose, including order changes and masks.
@group(0) @binding(0) var<storage, read> words: array<u32>;
@group(0) @binding(1) var<storage, read> atlas: array<u32>;
@group(0) @binding(2) var<storage, read_write> image: array<u32>;

fn point(i:u32)->vec2f{
    return vec2f(bitcast<f32>(words[i]),bitcast<f32>(words[i+1u]));
}
fn inside(p:vec2f, start:u32, count:u32)->bool{
    var cursor=start;
    for(var m=0u;m<count;m+=1u){
        let n=words[cursor];
        cursor+=1u;
        var a=point(cursor+2u*(n-1u));
        var odd=false;
        for(var j=0u;j<n;j+=1u){
            let b=point(cursor);
            if ((b.y>p.y)!=(a.y>p.y)) && (p.x < (a.x-b.x)*(p.y-b.y)/(a.y-b.y)+b.x){
                odd=!odd;
            }
            a=b;
            cursor+=2u;
        }
        if !odd{return false;}
    }
    return true;
}
fn edge(a:vec2f,b:vec2f,p:vec2f)->f32{
    return (b.x-a.x)*(p.y-a.y)-(b.y-a.y)*(p.x-a.x);
}
fn covers(a:vec2f,b:vec2f,d:f32)->bool{
    return d>0. || (d==0. && (b.y<a.y || (b.y==a.y && b.x>a.x)));
}
fn over(src:vec4f,dst:vec4f,mode:u32)->vec4f{
    let s=src.rgb;
    let d=dst.rgb;
    var blend=s;
    switch mode {
        case 1u:{blend=min(s+d,vec3f(1.));}
        case 2u:{blend=s*d;}
        case 3u:{blend=s+d-s*d;}
        default:{}
    }
    let alpha=src.a+dst.a*(1.-src.a);
    let rgb=src.a*(1.-dst.a)*s+dst.a*(1.-src.a)*d+src.a*dst.a*blend;
    return vec4f(rgb/alpha,alpha);
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3u){
    let width=words[0];
    if id.x>=width || id.y>=words[1]{return;}
    let p=vec2f(id.xy)+0.5;
    let tile=(id.y/16u)*words[2]+id.x/16u;
    let offset=words[3u+tile];
    let end=words[4u+tile];
    var pixel=0u;
    for(var i=offset;i<end;i+=1u){
        let tri=words[i];
        let draw=words[tri];
        let a=point(tri+1u);
        let b=point(tri+5u);
        let c=point(tri+9u);
        let u=edge(b,c,p);
        let v=edge(c,a,p);
        let w=edge(a,b,p);
        if !(covers(b,c,u)&&covers(c,a,v)&&covers(a,b,w)){continue;}
        if !inside(p,draw+13u,words[draw+12u]){continue;}
        let size=vec2u(words[draw+1u],words[draw+2u]);
        let uv=(u*point(tri+3u)+v*point(tri+7u)+w*point(tri+11u))/edge(a,b,c);
        let q=min(vec2u(max(uv,vec2f(0.))*vec2f(size)),size-vec2u(1u));
        let tint=vec4f(point(draw+4u),point(draw+6u));
        let dark=vec4f(point(draw+8u),point(draw+10u));
        let texel=unpack4x8unorm(atlas[words[draw]+q.y*size.x+q.x]);
        let rgb=texel.rgb*tint.rgb+(vec3f(1.)-texel.rgb)*dark.rgb*dark.a;
        let sample_rgba=vec4f(rgb,texel.a*tint.a);
        if sample_rgba.a>0.{
            pixel=pack4x8unorm(over(sample_rgba,unpack4x8unorm(pixel),words[draw+3u]));
        }
    }
    image[id.y*width+id.x]=pixel;
}
