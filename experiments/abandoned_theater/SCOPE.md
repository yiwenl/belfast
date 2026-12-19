# Scope：Abandoned Theater — 最後一場廣播

> 實驗位置：`experiments/abandoned_theater/`
>
> 狀態：Scope 已定案（僅實驗性質，**不撰寫也不執行自動化測試**，驗證僅限編譯與即時視覺檢查）。

## 1. 敘事與視覺定調

- **核心意象**：杉本博司 _Abandoned Theaters_（單色銀鹽、對稱坍塌老劇院、螢幕為唯一光源）× _NieR:Automata_（舞台中央錯落失衡的 24 台舊 CRT 塔）。
- 18 台 CRT 已經熄滅，5 台播完電影後只剩靜止的灰白餘光。**僅 `#15` 傾斜主螢幕（仰角 27°、偏右 26°）持續沿螢幕法向量發射發光粒子**，像整座廢墟裡最後一台還在作夢、還沒播完的螢幕。
- **現有資產**：
  - 場景幾何：[public/abandoned_theater.glb](public/abandoned_theater.glb)（含舞台木板與觀眾席裂紋水泥的 Normal / Roughness 貼圖與幾何置換）
  - 螢幕與相機座標：[public/crt_screens.json](public/crt_screens.json)
  - 建置腳本：[tools/build_scene.py](tools/build_scene.py) / [assets/abandoned_theater.blend](assets/abandoned_theater.blend)

## 2. 渲染與模擬管線

```mermaid
flowchart LR
    A["belfast::fluid3D (64³)<br/>滑鼠 Hover 擾動"] --> C["Particle Compute<br/>(預設 255k / 最高 500k)"]
    B["belfast::filament<br/>主螢幕法向量局部座標系"] --> C
    C --> D["3D Light Volume<br/>(RGBA16F 96×64×64)"]
    C --> G["HDR Scene Pass<br/>(RGBA16F)"]
    E["Baked Cycles Lightmap<br/>(UV2 2048² 靜態漫反射 GI)"] --> F["Theater + CRT Pass<br/>(地板 Normal + 6 亮屏即時高光)"]
    D --> F
    F --> G
    D --> H["Volumetric Fog<br/>(低解析度 32 步 Raymarch)"]
    G --> H
    H --> I["HDR Bloom<br/>(6 層 Tent Down/Up)"]
    I --> J["Tone Map + Silver Grain<br/>→ HDR / SDR Canvas"]
```

### A. 粒子模擬（單一螢幕發射 ＋ 雙流場疊加）

- **單一發射源**：僅讀取 `crt_screens.json` 中 `role == "hero"` 的 `#15` 螢幕矩形（`center / right / up / normal / width / height`），於螢幕面內隨機出生並附帶沿 `normal` 的初速。
- **法向量渦環（[`belfast::filament`](../../crates/belfast/src/filament/README.md)）**：
  - `FilamentSimulation` 原點維持 `[0, 0, 0]`。粒子以主螢幕正交基底 `emitter_rot`（`+Y = normal`、`+X = right`、`+Z = up`）轉入局部座標，用 `filament_segment_velocity()` 計算各環的誘導速度，加權後轉回世界座標。
  - 每個渦環對粒子的影響在自身壽命的前 5% 平滑增至峰值，隨後逐漸衰減，到重生前降至零。此權重只影響微塵，渦環本身仍沿用引擎的模擬。
  - 隨粒子 `age` 漸增微弱世界 `+Y` 浮力，形成「沿玻璃法向量射出 → 渦環翻捲 → 失速上飄消散」弧線。
- **互動流場（[`belfast::fluid3D`](../../crates/belfast/src/fluid3d/README.md)）**：
  - 復用 `experiments/ribbon03` 模式：於舞台與羽流路徑配置 `64³` 世界空間流體體積（約 `10 × 10 × 10 m`）。
  - **滑鼠直接移動（Hover）**投影至沿主螢幕法向量展開的虛擬互動面／圓柱，呼叫 `fluid.add_force(...)` 擾動粒子；進行 Orbit / Pan 鏡頭操作時自動暫停注入。
- 微塵預設 **255,000 顆**（Tweakpane 可調 10k–500k），Size 為 1.71，Brightness 為 4.29。每顆都是不透明的純白實心圓點，依深度互相遮擋。粒子隨壽命與距離縮小消散。超過 100k 時，縮小單顆面積並降低其對體積光的貢獻，維持單顆顏色不變。
- Speed 預設 0.55，控制發射速度、浮力、粒子老化與渦環的運動速度。Filament influence 預設 1.0，只控制渦環對粒子的影響。滑鼠流場獨立運作。
- Life (×) 只調整微塵壽命，範圍 0.1–2.0，預設 0.6。1.0 對應原本隨機的 5–8 秒模擬時間。調整時保留每顆粒子的生命進度，渦環壽命不變。

### B. 光照架構（已確認混搭方案）

1. **靜態螢幕漫反射 Lightmap（Blender Cycles Bake）**：
   - 為靜態劇場＋CRT 外殼建立無重疊 `UVMap_Light`（UV2），用 Cycles 烘焙一張 `2048×2048` 靜態漫反射直接＋間接光貼圖，以單次貼圖採樣還原 6 台亮屏的真實軟陰影與空間彈跳光。
2. **地板與暗屏玻璃的即時鏡面高光（6 台矩形面光 Specular-only）**：
   - 使用 `crt_screens.json` 中 6 台亮屏的矩形幾何，在 fragment shader 對舞台木板、觀眾席水泥（吃 Normal / Roughness Map）與暗屏曲面玻璃計算視角相關的 GGX 高光，確保轉動鏡頭時反光真實滑動。
3. **動態粒子 3D 光照體積（`RGBA16Float` 3D Texture）**：
   - 復用 `experiments/firefly_forest` 的 `light_volume.rs` 架構（先 additive splat 進 2D array slices，再單一 compute pass 拷貝進 `96 × 64 × 64` `RGBA16Float` 3D 貼圖，避開 `wgpu 30` WebGPU `depth_slice` 限制）。
   - 表面採樣時同時取 3 點中心差分估計局部光強梯度 $\nabla L$ 作為主入射方向，讓移動中的粒子也能在木地板與濕水泥上打出有方向性的法線高光。

### C. Volumetric Fog ＋ HDR Bloom

- **Volumetric Fog**（復用 `experiments/beyond` / `experiments/firefly_forest` 低解析度 raymarch + 深度感知升採樣）：
  - 半／四分之一解析度、24–32 步 raymarch，搭配 seeded `32³` 緩慢漂移 3D 噪點與貼地高度分佈。
  - 每個步進點同時累加 **(1) 6 台亮屏的圓錐／距離散射光束** 與 **(2) 粒子 3D 光照體積採樣**，讓發光粒子本身照亮周圍濃霧。
- **HDR Bloom & 銀鹽後製**（復用 `experiments/beyond` `post.rs`）：
  - 全程線性 `RGBA16Float` 渲染，經 6 層 tent-filter downsample/upsample Bloom 後，執行 ACES 色調映射、銀鹽單色調色與微細底片顆粒。
  - WebGPU 畫布支援 extended sRGB 且顯示器回報高動態範圍時，預設使用 HDR。高光峰值預設為 SDR 參考白的 3 倍，保留原本暗部曲線。其餘情況預設使用 SDR。

### D. 攝影機控制與安全邊界（`OrbitalControl`）

- 復用 `belfast::controls::OrbitalControl`，起始視角為 `crt_screens.json` 的 `stage_34`（提供一鍵切換 `wide`）。
- **手勢分工（已確認）**：滑鼠 Hover ＝ 擾動 `fluid3D`；左鍵拖曳 ＝ Orbit；滾輪 ＝ Zoom；Shift + 拖曳（或中鍵）＝ Pan。
- **防跑進舞台側的硬性邊界**：
  - `yaw ∈ [-52°, +52°]`（以觀眾席正視舞台 `+Z` 為 0°）
  - `pitch` 維持於觀眾席地板之上、天花板桁架之下
  - `radius ∈ [3.2, 12.0]` m
  - 鏡頭世界座標 `cam.z >= 0.85`（舞台前緣在 `z = 0`），同步限制 Pan 目標，避免穿牆或繞至舞台側面／後台。

## 3. Tweakpane 控制項

- **Camera**：Preset（Wide / Stage 3/4）、FOV、Reset
- **Particles & Filament** 提供 Count (10k–500k)、Size、Brightness、Speed、Life (×)、Filament influence、Updraft、Vortex、Ring、Buoyancy 與 Show rings。
- **Fluid 3D**：Enabled、Mouse Force、Brush Radius、Influence、Vorticity、Clear Fluid
- **Lighting & Volume** 提供 Lightmap、Specular、Other CRTs 與 Dust light。Other CRTs 同步調整五台次要亮屏的亮度、即時反光與霧中光束。烘焙的漫反射由 Lightmap 整體控制。
- **Volumetric Fog** 提供 Enabled、Density、CRT beams、Scatter 與 Speed。
- **Post-processing** 提供 Output（HDR / SDR）、HDR peak ×（1–6）、HDR bloom、Intensity、Radius、Threshold、Exposure、Film grain 與 Show FPS。

## 4. 明確排除（Out of Scope）

- 不撰寫也不執行任何自動化測試（Rust / Vitest / Playwright 皆略過）
- 不做多螢幕同時 emit 或動態影像播放
- 不做即時粒子陰影貼圖或光追反射
- 不做音效、Kinect/WebSocket 追蹤、Benchmark 框架或錄影輸出

## 5. 實作里程碑

1. **M1 — Blender Lightmap 烘焙**：在 `tools/build_scene.py` 補 UV2 展開並由 Cycles 烘焙 `2048×2048` 靜態漫反射 `lightmap.png`，同步更新 `abandoned_theater.glb`。
2. **M2 — Belfast Experiment 骨架＋靜態打光**：建立 `experiments/abandoned_theater`（最小 Rust/Wasm/Vite 骨架），載入 GLB、Lightmap、地板 Normal/Roughness、6 台矩形高光與受限 `OrbitalControl`。
3. **M3 — 單一螢幕法向量粒子＋`fluid3D` 互動**：串接局部座標系 `belfast::filament`＋`belfast::fluid3D` 滑鼠擾動。
4. **M4 — 3D 粒子光貼圖＋Volumetric Fog＋HDR Bloom**：實作 `RGBA16Float` 3D 光照體積、表面梯度高光、體積霧散射與 6 層 Bloom＋銀鹽後製。
