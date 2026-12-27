Shader "Luma/Attachment"
{
    Properties
    {
        _MainTex ("Image", 2D) = "white" {}
        _Tint ("Light", Vector) = (1,1,1,1)
        _Dark ("Dark", Vector) = (0,0,0,0)
        [HideInInspector] _Src ("Source", Float) = 1
        [HideInInspector] _Dst ("Destination", Float) = 10
    }
    SubShader
    {
        Tags { "Queue"="Transparent" "RenderType"="Transparent" }
        Cull Off
        ZWrite Off
        Blend [_Src] [_Dst], One OneMinusSrcAlpha
        Pass
        {
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "UnityCG.cginc"
            sampler2D _MainTex;
            float4 _Tint, _Dark;
            struct Output { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; };
            Output vert(float4 vertex : POSITION, float2 uv : TEXCOORD0)
            {
                Output o;
                o.pos = UnityObjectToClipPos(vertex);
                o.uv = uv;
                return o;
            }
            float4 frag(Output i) : SV_Target
            {
                float4 c = tex2D(_MainTex, i.uv);
                float3 rgb = c.rgb * _Tint.rgb + (1 - c.rgb) * _Dark.rgb * _Dark.a;
                float alpha = c.a * _Tint.a;
                return float4(saturate(rgb) * alpha, alpha);
            }
            ENDCG
        }
    }
}
