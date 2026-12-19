#!/usr/bin/env python3
"""Merge craft-i18n catalogs with HM's data-driven label translations.

Since TextureCraft 0.7.4 the engine no longer embeds translation tables: the
upstream build.rs generates them with craft-i18n-build from CRAFT_I18N_DIR, a
directory laid out as locales/<code>/{common,texturecraft}.tsv. This script
assembles the app half of that layout for the nine HM locales:

  locales/<code>/texturecraft.tsv  merged app catalog. On a (context, source)
      collision the craft-i18n row wins (upstream authority), then HM's
      data-driven label rows (materials/masks/brushes/alphas/environments),
      then the previous HM rows (gap fill; re-running is idempotent).
  locales/<code>/common.tsv        byte copy of the craft-i18n shared catalog.

The craft-i18n checkout must sit at the revision pinned in craft-i18n.rev;
run scripts/fetch_craft_i18n.sh to (re)create it under third_party/.
"""
import os
import shutil
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
CI_DIR = os.path.join(ROOT, "third_party", "craft-i18n")
LOCALES_DIR = os.path.join(ROOT, "locales")

# HM locale folder name -> craft-i18n locale folder name (lowercase there).
CI_LOCALES = {
    "ar": "ar",
    "de": "de",
    "es": "es",
    "fr": "fr",
    "it": "it",
    "ja": "ja",
    "ko": "ko",
    "pt-BR": "pt-br",
    "zh-Hans": "zh-hans",
}

def read_catalog_rows(path):
    """Read a catalog TSV into (context, source, translation) triples.

    Skips comments and blank lines; keeps every data row verbatim (the \\t /
    \\n / \\\\ escapes are part of the catalog format and stay as written).
    """
    rows = []
    with open(path, "r", encoding="utf-8-sig") as f:
        for line in f:
            line = line.rstrip("\r\n")
            if not line.strip() or line.lstrip("\t ").startswith("#"):
                continue
            fields = line.split("\t")
            if len(fields) == 3:
                rows.append((fields[0], fields[1], fields[2]))
    return rows

def escape_tsv(s: str) -> str:
    """Escape for TSV: craft-i18n uses \\t and \\n."""
    return s.replace('\\', '\\\\').replace('\t', '\\t').replace('\n', '\\n')

# ---------------------------------------------------------------------------
# Data-driven labels (material/mask/brush/alpha names, categories, lighting
# environments). These live in the engine crates as static catalog keys but are
# not part of the UI-chrome i18n module TABLEs, so the UI previously showed them
# in English. After wrapping the display sites with tr() in shelf_entry.rs and
# dock.rs, these rows make them follow the chosen language (falling back to the
# English source when a locale has no translation for a given name).
#
# zh-Hans gets full coverage; the other locales get the shared category and
# environment names (the most visible groupings) and fall back to English for the
# per-asset names.
# ---------------------------------------------------------------------------

# English -> Simplified Chinese, full coverage of the data-driven labels.
ZH = {
    # Material shelf categories (crates/engine/src/materials.rs).
    "Metal": "金属", "Wood": "木材", "Stone & Masonry": "石材与砌体",
    "Plastic & Rubber": "塑料与橡胶", "Fabric & Leather": "织物与皮革",
    "Ceramic & Glass": "陶瓷与玻璃", "Organic": "有机物",
    # Metals
    "Steel": "钢", "Steel Stainless": "不锈钢", "Steel Dark": "暗色钢",
    "Iron Raw": "生铁", "Cast Iron": "铸铁", "Copper": "铜",
    "Copper Hammered": "锤纹铜", "Copper Oxidized": "氧化铜",
    "Brass": "黄铜", "Brass Tarnished": "氧化黄铜", "Bronze": "青铜",
    "Bronze Statue": "青铜雕像", "Gold Polished": "抛光金",
    "Gold Dirty": "脏金", "Silver": "银", "Aluminium Raw": "生铝",
    "Aluminium Brushed": "拉丝铝", "Aluminium Scratched": "划痕铝",
    "Steel Brushed Anisotropic": "各向异性拉丝钢", "Chrome": "铬",
    "Chrome Smudged": "污渍铬", "Titanium": "钛", "Nickel": "镍",
    "Platinum": "铂", "Zinc": "锌", "Cobalt": "钴",
    "Steel Galvanized": "镀锌钢", "Steel Water Stained": "水渍钢",
    "Steel Painted Worn": "磨损漆面钢", "Steel Painted Rust Leaks": "渗锈漆面钢",
    "Rust": "铁锈", "Iron Rusted": "生锈铁",
    # Woods
    "Wood Varnished": "上漆木材", "Oak": "橡木", "Walnut": "胡桃木",
    "Pine": "松木", "Plywood": "胶合板", "Bark": "树皮", "Maple": "枫木",
    "Cherry": "樱桃木", "Bamboo": "竹", "Wood Painted": "油漆木",
    "Wood Chipped Paint": "掉漆木材", "Wood Weathered": "风化木材",
    # Stone, masonry and earth
    "Concrete": "混凝土", "Concrete Dirty": "脏混凝土",
    "Brick Red": "红砖", "Brick Mossy": "长满青苔的砖",
    "Tiles Ceramic": "陶瓷砖", "Marble": "大理石", "Marble Black": "黑大理石",
    "Granite": "花岗岩", "Cobblestone": "鹅卵石", "Sandstone": "砂岩",
    "Terrazzo": "水磨石", "Slate": "板岩", "Stone Mossy": "长满青苔的石头",
    "Asphalt": "沥青", "Gravel": "砾石", "Sand": "沙", "Mud": "泥土",
    # Ceramic and glass
    "Ceramic White": "白瓷", "Glass Clear": "透明玻璃",
    "Glass Frosted": "磨砂玻璃",
    # Plastic and rubber
    "Rubber": "橡胶", "Plastic Dusty": "积灰塑料",
    "Plastic Glossy": "亮光塑料", "Plastic Grimy": "污垢塑料",
    "Plastic Matte": "哑光塑料", "Plastic Scuffed": "刮花塑料",
    "Plastic Textured": "纹理塑料", "Carbon Fiber": "碳纤维",
    "Car Paint": "车漆",
    # Fabric and leather
    "Denim": "牛仔布", "Fabric Cotton": "棉布", "Leather": "皮革",
    "Leather Black": "黑皮革", "Leather Worn": "磨损皮革",
    "Linen": "亚麻", "Velvet": "天鹅绒", "Wool": "羊毛",
    # Organic and misc
    "Bone": "骨头", "Paper": "纸", "Plaster": "石膏",
    "Candle Wax": "蜡烛", "Clay Earthenware": "陶土", "Cork": "软木",
    "Moss": "苔藓", "Ice": "冰", "Snow": "雪", "Skin": "皮肤",
    "Mossy": "长满青苔", "Military Paint": "军绿漆",
    "Paint Sun Faded": "日晒褪色漆",
    # Smart masks (crates/engine/src/smart_masks.rs).
    "Edges Worn": "磨损边缘", "Edges Chipped": "崩边",
    "Dirt in Cavities": "凹陷积灰", "Dust from Top": "顶部落尘",
    "Ground Dirt": "地面泥土", "Rust Leaks": "渗锈", "Scratches": "划痕",
    "Grunge Blotches": "污斑", "Paint Chips": "掉漆",
    "Fingerprints": "指纹", "Edges Soft": "柔和边缘",
    "Edges Sharp": "锐利边缘", "Exposed Areas": "裸露区域",
    "Thin Areas": "薄处", "Dust in Cavities": "凹陷积尘",
    "Moss from Top": "顶部苔藓", "Water Stains": "水渍",
    "Sun Faded": "日晒褪色", "Snow from Top": "顶部积雪",
    "Moss from Ground": "地面苔藓", "Rust in Cavities": "凹陷积锈",
    "Edge Scratches": "边缘划痕", "Dirt Streaks": "污渍条纹",
    "Occluded Areas": "遮蔽区域",
    # Brush preset categories (crates/paint/src/presets.rs).
    "Basic": "基础", "Wear and grunge": "磨损与污渍", "Details": "细节",
    # Brush preset names.
    "Basic hard": "硬质基础笔", "Basic soft": "软质基础笔",
    "Airbrush": "喷枪", "Square": "方笔", "Dots": "点笔",
    "Dry brush": "干笔", "Chalk": "粉笔", "Spray": "喷涂",
    "Grunge": "污渍笔", "Splatter": "飞溅", "Drips": "滴落",
    "Fur": "毛发", "Rivets": "铆钉", "Stitches": "缝线",
    "Stars": "星形", "Chips": "碎屑", "Cracks": "裂纹",
    # Alpha library categories (crates/paint/src/alphas.rs).
    "Grunge spots": "污点", "Hard surface": "硬表面",
    "Stencil letters": "镂空字母",
    # Alpha library names.
    "Soft round": "柔和圆形", "Hard round": "硬圆形",
    "Rectangle": "矩形", "Triangle": "三角形", "Hexagon": "六边形",
    "Ring": "圆环", "Cross": "十字", "Star": "星形", "Sparkle": "闪光",
    "Star 6": "六芒星", "Arrow": "箭头", "Dots grid": "点阵",
    "Sponge": "海绵", "Grunge spots": "污点", "Speckle": "斑点",
    "Fur strands": "毛束", "Leaf": "叶子", "Wood knot": "木结",
    "Rivet": "铆钉", "Bolt head": "螺栓头", "Screw slot": "一字螺丝",
    "Screw cross": "十字螺丝", "Vent slots": "通风槽",
    "Fabric stamp": "织物印章", "Bricks stamp": "砖块印章",
    # Lighting environments (crates/core/src/project.rs).
    "Studio Soft": "柔光摄影棚", "Studio Contrast": "高对比摄影棚",
    "Overcast": "阴天", "Sunset": "日落", "Warehouse": "仓库", "Night": "夜晚",
    # Properties / mask / brush / stencil panel hints (crates/ui-egui/src/dock.rs).
    # These are tr() calls in the properties panel whose keys are not in the UI
    # TABLE, so without these rows tr() fell back to the English source.
    "No properties found": "未找到属性",
    "Select a layer to paint on": "选择一个要绘制到的图层",
    "No project is open": "未打开任何项目",
    "Parameters": "参数",
    "Blending options": "混合选项",
    "Blending mode of the effect": "效果的混合模式",
    "Apply blending mode to all channels": "将混合模式应用到所有通道",
    "Apply opacity to all channels": "将不透明度应用到所有通道",
    "Apply both to all channels": "将两者应用到所有通道",
    "Copy channel blending settings": "复制通道混合设置",
    "Paste channel blending settings": "粘贴通道混合设置",
    "Channels dragged": "拖动的通道",
    "These are the brush's material channels, the same ones Paint writes and the Material tab shows. A channel the selected layer does not have is skipped.":
        "这些是笔刷的材质通道，与画笔写入、材质页显示的是同一组；所选图层没有的通道会被跳过。",
    "Solo layer": "仅显示该图层",
    "Solo layer without its mask": "仅显示该图层（不含遮罩）",
    "Alt+click: show only this layer. Alt+Shift+click: without its mask.":
        "Alt+单击：仅显示该图层。Alt+Shift+单击：不含其遮罩。",
    "Create smart mask": "创建智能遮罩",
    "Copy mask to clipboard": "复制遮罩到剪贴板",
    "Mask copied to the clipboard": "遮罩已复制到剪贴板",
    "Export mask to file...": "导出遮罩到文件...",
    "Position X": "位置 X", "Position Y": "位置 Y",
    "Size X": "大小 X", "Size Y": "大小 Y",
    "Flip U": "翻转 U", "Flip V": "翻转 V",
    "Flip the copy's image": "翻转复制的图像",
    "Mirror across": "沿轴镜像",
    "Keep proportions": "保持比例",
    "Width and height follow each other by the image's aspect": "宽高按图像比例互相联动",
    "Roundness": "圆角",
    "Reset stencil": "重置图版",
    "Put the stencil back in the middle of the view at its starting size and rotation":
        "将图版还原到视图中央的初始大小与旋转",
    "Drop an image from the Assets panel here to use it as the stencil":
        "从资产面板拖一张图到这里作为图版",
    "S + left-drag rotates (with Shift in 15° steps), S + right-drag scales, S + middle-drag moves; or use Position X / Y.":
        "S+左拖旋转（加 Shift 按 15° 步进），S+右拖缩放，S+中拖移动；或使用位置 X / Y。",
    "Use this brush (keeps its size)": "使用此笔刷（保留其大小）",
    "Ctrl+Shift+right-drag: size and hardness in fine steps.":
        "Ctrl+Shift+右拖：以细步长调整大小和硬度。",
    "Aligned": "已对齐",
    "Not aligned: every stroke starts at the source. V + click sets a new source.":
        "未对齐：每一笔都从源点起笔。V+单击设定新源点。",
    "On: the offset from the first stroke is kept. Off: every stroke starts at the source point.":
        "开启：保留与第一笔的偏移。关闭：每一笔都从源点起笔。",
    # File > New project dialog (crates/ui-egui/src/new_project_advanced.rs).
    "Select a 3D mesh first": "请先选择一个 3D 网格",
    "The mesh file to paint. Create is available once one is selected.":
        "用于绘制其上的网格文件。选中一个后方可创建。",
    "No file selected": "未选择文件",
    "Templates set the starting channels, resolution, normal map format and shader settings.":
        "模板设定初始通道、分辨率、法线贴图格式与着色器设置。",
    "Document resolution (px)": "文档分辨率（px）",
    "The texture size of every texture set. It can be changed later.":
        "每个纹理集的贴图尺寸，之后可改。",
    "Green channel convention of normal maps: OpenGL (Y+) or DirectX (Y-). Imported and exported normal maps follow it.":
        "法线贴图的绿色通道约定：OpenGL（Y+）或 DirectX（Y-）。导入和导出的法线贴图都遵循它。",
    "UV Tile settings (UDIMs)": "UV 平铺设置（UDIM）",
    "Paint meshes whose UVs span several UV tiles (UDIMs)":
        "绘制 UV 跨越多个 UV 平铺（UDIM）的网格",
    "You can enable or disable UV tiles later in Texture Set Settings.":
        "之后可在“纹理集设置”中启用或关闭 UV 平铺。",
    "Use UV Tile workflow": "使用 UV 平铺工作流",
    "Tick Use UV Tile workflow first": "请先勾选“使用 UV 平铺工作流”",
    "Import settings": "导入设置",
    "Keep the cameras stored in the mesh file": "保留网格文件中存储的摄像机",
    "Import cameras": "导入摄像机",
    "Import mesh normal maps and baked maps for all materials.":
        "为所有材质导入网格法线贴图和烘焙贴图。",
    "Add": "添加",
    "Normal map filename: <texture set>_normal": "法线贴图文件名：<纹理集>_normal",
    # Project form helpers (crates/ui-egui/src/project_form.rs): tangent space,
    # UV tiles, auto-unwrap, physical size and color management rows.
    "Compute the tangent space of normal maps per pixel instead of per vertex":
        "逐像素而非逐顶点计算法线贴图的切空间",
    "Compute tangent space per fragment": "逐片元计算切空间",
    "Each material keeps its UV tiles in one texture set, and strokes paint across tiles":
        "每个材质将其 UV 平铺保留在同一个纹理集中，笔触可跨平铺绘制",
    "Keep UV tiles together per material": "每个材质的 UV 平铺归并为一组",
    "Each UV tile becomes a texture set of its own": "每个 UV 平铺各自成为一个纹理集",
    "Use a separate texture set for each tile": "为每个平铺使用独立的纹理集",
    "Generate UVs for meshes that have none": "为没有 UV 的网格生成 UV",
    "Auto-unwrap": "自动展 UV",
    "Auto-unwrap options": "自动展 UV 选项",
    "Physical size": "物理尺寸",
    "The real-world size of one unit of the mesh": "网格中一个单位的现实尺寸",
    "Use the unit scale stored in the mesh file": "使用网格文件中存储的单位比例",
    "Use the mesh file’s unit scale": "使用网格文件的单位比例",
    "Set the size of one unit yourself": "自行设定一个单位的尺寸",
    "Custom unit scale": "自定义单位比例",
    "1 unit =": "1 单位 =",
    "cm": "厘米",
    "Fill layers of applied materials are scaled in physical size instead of UV space":
        "所施材质的填充图层按物理尺寸而非 UV 空间缩放",
    "Scale material fills in real-world units": "按现实单位缩放材质填充",
    "Color management": "色彩管理",
    "Configuration": "配置",
    "Legacy works in linear sRGB. OpenColorIO manages color through a configuration":
        "旧模式在线性 sRGB 下工作；OpenColorIO 通过配置管理色彩",
    "Configuration file": "配置文件",
    "A custom OpenColorIO configuration file": "自定义的 OpenColorIO 配置文件",
    "Color settings": "色彩设置",
    "Working color space": "工作色彩空间",
    "The color space layers are blended in": "图层在其中混合的色彩空间",
    "Standard sRGB color space": "标准 sRGB 色彩空间",
    "The color space of sRGB images and colors": "sRGB 图像和颜色的色彩空间",
    "Bitmap import color space defaults": "位图导入的色彩空间默认值",
    "Material color space default": "材质色彩空间默认值",
    "The color space of material inputs that do not state one":
        "未声明色彩空间的材质输入所用的色彩空间",
    "Export color spaces": "导出色彩空间",
    # Worker-stopped fault toasts (HM port, 2026-12-19): the three raw-English
    # EngineError::Other sites in link_import.rs / lib.rs / paint_release.rs are
    # now wrapped with tr()/trf() like their already-translated siblings ("The
    # bake worker stopped" → 烘焙进程已停止). The upstream craft-i18n catalogs
    # carry none of these keys, so zh-Hans needs these rows or tr() falls back.
    "the material import stopped": "材料导入进程已停止",
    "the MaterialCraft cook stopped": "MaterialCraft 烘焙进程已停止",
    "GPU stroke readback failed: {message}": "GPU 笔画回读失败：{message}",
}

# ---------------------------------------------------------------------------
# Framework dialog family (craft-libs crates/ui-panels/src/dialog/words.rs,
# DialogWords): the runtime's prompts, the unsaved-changes question, the
# recovery dialog, the job-progress window and the full-window parts. These
# words reach the screen through the framework's host, not the app's tr() path.
# The upstream zh-hans catalogs carry none of these rows, so every one of them
# fell back to English — which renders garbled on OHOS, where the English
# fallback cannot draw. Keys are the English source texts verbatim (the catalog
# lookup matches them exactly); template keys keep their {name}-style
# placeholders, as keeps_placeholders requires.
# ---------------------------------------------------------------------------
DIALOG_ZH = {
    # Prompt family.
    "Delete {name}?": "删除“{name}”？",
    "Delete {things}? {names}": "删除{things}？{names}",
    "Damaged file": "文件已损坏",
    "“{name}” has damaged data. Open it anyway?": "“{name}”的数据已损坏。仍要打开吗？",
    "Open Anyway": "仍然打开",
    "File changed": "文件已更改",
    "“{name}” was changed by another app after it was opened or saved here.":
        "“{name}”在打开或保存后被其他应用更改。",
    "Replace it with this document, or cancel and use Save As to keep both.":
        "用当前文档替换它，或取消并另存为以同时保留两者。",
    "Replace file": "替换文件",
    "“{name}” already exists. Replace it?": "“{name}”已存在。要替换吗？",
    "The name in the save dialog was “{answered}”.": "保存对话框中的名称是“{answered}”。",
    "Delete mask": "删除遮罩",
    "Apply the mask to the layer before removing it?": "移除前要先将遮罩应用到图层吗？",
    "Delete vector mask": "删除矢量遮罩",
    "Delete the vector mask?": "删除矢量遮罩？",
    "Confirm": "确认",
    # Unsaved-changes question.
    "Do you want to save the changes you made to “{name}” before closing?":
        "关闭前要保存对“{name}”所做的更改吗？",
    "Do you want to save the changes you made to “{name}” before quitting?":
        "退出前要保存对“{name}”所做的更改吗？",
    "Revert “{name}” to the last saved version? Your changes will be lost.":
        "要将“{name}”恢复到上次保存的版本吗？你的更改将丢失。",
    "Apply to All": "全部应用",
    # Recovery dialog.
    "Recover Unsaved Work": "恢复未保存的工作",
    "“{name}” has unsaved changes from an earlier run, autosaved {age}.":
        "“{name}”有来自上次运行的未保存更改，自动保存于{age}。",
    "Password-protected": "受密码保护",
    "Not Now": "暂不",
    # Job progress window.
    "Continue in Background": "在后台继续",
    # Full-window parts.
    "Updating preview": "正在更新预览",
    "Preview failed: {error}": "预览失败：{error}",
    "Preview unavailable": "预览不可用",
}

# The count words' plural forms (@plural rows), English "one|other" -> the
# translation's forms. zh-Hans has a single form for every count.
DIALOG_ZH_PLURAL = {
    "{n} session has unsaved changes:|{n} sessions have unsaved changes:": "{n} 个会话有未保存的更改：",
}

# Shared groupings the non-Chinese locales translate; per-asset names fall back
# to the English source. Keys are the English category/environment names.
OTHER = {
    "fr": {
        "Metal": "Métal", "Wood": "Bois", "Stone & Masonry": "Pierre et maçonnerie",
        "Plastic & Rubber": "Plastique et caoutchouc", "Fabric & Leather": "Tissu et cuir",
        "Ceramic & Glass": "Céramique et verre", "Organic": "Organique",
        "Basic": "De base", "Wear and grunge": "Usure et salissure", "Details": "Détails",
        "Hard surface": "Surface dure", "Stencil letters": "Lettres pochoir",
        "Studio Soft": "Studio doux", "Studio Contrast": "Studio contraste",
        "Overcast": "Nuageux", "Sunset": "Coucher de soleil", "Warehouse": "Entrepôt", "Night": "Nuit",
    },
    "de": {
        "Metal": "Metall", "Wood": "Holz", "Stone & Masonry": "Stein und Mauerwerk",
        "Plastic & Rubber": "Kunststoff und Gummi", "Fabric & Leather": "Stoff und Leder",
        "Ceramic & Glass": "Keramik und Glas", "Organic": "Organisch",
        "Basic": "Basis", "Wear and grunge": "Verschleiß und Schmutz", "Details": "Details",
        "Hard surface": "Harte Oberfläche", "Stencil letters": "Schablonenbuchstaben",
        "Studio Soft": "Studio weich", "Studio Contrast": "Studio Kontrast",
        "Overcast": "Bewölkt", "Sunset": "Sonnenuntergang", "Warehouse": "Lager", "Night": "Nacht",
    },
    "es": {
        "Metal": "Metal", "Wood": "Madera", "Stone & Masonry": "Piedra y mampostería",
        "Plastic & Rubber": "Plástico y goma", "Fabric & Leather": "Tela y cuero",
        "Ceramic & Glass": "Cerámica y vidrio", "Organic": "Orgánico",
        "Basic": "Básico", "Wear and grunge": "Desgaste y suciedad", "Details": "Detalles",
        "Hard surface": "Superficie dura", "Stencil letters": "Letras de estarcido",
        "Studio Soft": "Estudio suave", "Studio Contrast": "Estudio contraste",
        "Overcast": "Nublado", "Sunset": "Atardecer", "Warehouse": "Almacén", "Night": "Noche",
    },
    "it": {
        "Metal": "Metallo", "Wood": "Legno", "Stone & Masonry": "Pietra e muratura",
        "Plastic & Rubber": "Plastica e gomma", "Fabric & Leather": "Tessuto e cuoio",
        "Ceramic & Glass": "Ceramica e vetro", "Organic": "Organico",
        "Basic": "Base", "Wear and grunge": "Usura e sporco", "Details": "Dettagli",
        "Hard surface": "Superficie dura", "Stencil letters": "Lettere mascherate",
        "Studio Soft": "Studio morbido", "Studio Contrast": "Studio contrasto",
        "Overcast": "Coperto", "Sunset": "Tramonto", "Warehouse": "Magazzino", "Night": "Notte",
    },
    "pt-BR": {
        "Metal": "Metal", "Wood": "Madeira", "Stone & Masonry": "Pedra e alvenaria",
        "Plastic & Rubber": "Plástico e borracha", "Fabric & Leather": "Tecido e couro",
        "Ceramic & Glass": "Cerâmica e vidro", "Organic": "Orgânico",
        "Basic": "Básico", "Wear and grunge": "Desgaste e sujeira", "Details": "Detalhes",
        "Hard surface": "Superfície dura", "Stencil letters": "Letras de estêncil",
        "Studio Soft": "Estúdio suave", "Studio Contrast": "Estúdio contraste",
        "Overcast": "Nublado", "Sunset": "Pôr do sol", "Warehouse": "Armazém", "Night": "Noite",
    },
    "ja": {
        "Metal": "金属", "Wood": "木材", "Stone & Masonry": "石と石造り",
        "Plastic & Rubber": "プラスチックとゴム", "Fabric & Leather": "布と革",
        "Ceramic & Glass": "陶器とガラス", "Organic": "有機物",
        "Basic": "基本", "Wear and grunge": "摩耗と汚れ", "Details": "ディテール",
        "Hard surface": "硬質表面", "Stencil letters": "ステンシル文字",
        "Studio Soft": "スタジオ ソフト", "Studio Contrast": "スタジオ コントラスト",
        "Overcast": "曇り", "Sunset": "夕暮れ", "Warehouse": "倉庫", "Night": "夜",
    },
    "ko": {
        "Metal": "금속", "Wood": "나무", "Stone & Masonry": "석재 및 석공",
        "Plastic & Rubber": "플라스틱 및 고무", "Fabric & Leather": "직물 및 가죽",
        "Ceramic & Glass": "도자기 및 유리", "Organic": "유기물",
        "Basic": "기본", "Wear and grunge": "마모 및 얼룩", "Details": "세부",
        "Hard surface": "경질 표면", "Stencil letters": "스텐실 문자",
        "Studio Soft": "스튜디오 부드러운", "Studio Contrast": "스튜디오 대비",
        "Overcast": "흐림", "Sunset": "일몰", "Warehouse": "창고", "Night": "밤",
    },
    "ar": {
        "Metal": "معادن", "Wood": "خشب", "Stone & Masonry": "حجر وبلوكات",
        "Plastic & Rubber": "بلاستيك و مطاط", "Fabric & Leather": "قماش و جلد",
        "Ceramic & Glass": "سيراميك و زجاج", "Organic": "عضوي",
        "Basic": "أساسي", "Wear and grunge": "تآكل وأوساخ", "Details": "تفاصيل",
        "Hard surface": "سطح صلب", "Stencil letters": "حروف قوالب",
        "Studio Soft": "استوديو ناعم", "Studio Contrast": "استوديو تباين",
        "Overcast": "غائم", "Sunset": "غروب", "Warehouse": "مستودع", "Night": "ليل",
    },
}

def data_pairs(code: str):
    """(source, translation) rows for the data-driven labels in `code`.

    Only rows whose translation differs from the English source are emitted, so a
    locale that lacks a given name contributes no row and tr() falls back to it.
    """
    table = OTHER.get(code, ZH if code == "zh-Hans" else {})
    return [(src, table[src]) for src in table if table.get(src) and table[src] != src]

def main():
    ci_locales = os.path.join(CI_DIR, "locales")
    if not os.path.isdir(ci_locales):
        print("ERROR: craft-i18n checkout missing: " + CI_DIR, file=sys.stderr)
        print("Run scripts/fetch_craft_i18n.sh first.", file=sys.stderr)
        return 1
    # Snapshot the previous HM output before overwriting, so gap-fill rows
    # survive re-runs (the merge is idempotent: craft-i18n rows always win).
    prev_rows = {}
    for code in CI_LOCALES:
        path = os.path.join(LOCALES_DIR, code, "texturecraft.tsv")
        prev_rows[code] = read_catalog_rows(path) if os.path.isfile(path) else []
    grand = 0
    for code, ci_code in CI_LOCALES.items():
        ci_tex = os.path.join(ci_locales, ci_code, "texturecraft.tsv")
        ci_com = os.path.join(ci_locales, ci_code, "common.tsv")
        if not os.path.isfile(ci_tex) or not os.path.isfile(ci_com):
            print(f"ERROR: craft-i18n has no catalogs for {ci_code}: {ci_tex}", file=sys.stderr)
            return 1
        # Merge priority on (context, source): craft-i18n rows (upstream
        # authority) win, then HM's data-driven label rows, then the previous
        # HM rows fill any remaining gap.
        seen = set()
        merged = []
        def take(rows):
            for ctx, src, tr in rows:
                key = (ctx, src)
                if key not in seen:
                    seen.add(key)
                    merged.append((ctx, src, tr))
        ci_rows = read_catalog_rows(ci_tex)
        take(ci_rows)
        dialog_rows = [("", escape_tsv(src), escape_tsv(tr)) for src, tr in DIALOG_ZH.items()] if code == "zh-Hans" else []
        plural_rows = [("@plural", escape_tsv(src), escape_tsv(tr)) for src, tr in DIALOG_ZH_PLURAL.items()] if code == "zh-Hans" else []
        take(dialog_rows)
        take(plural_rows)
        dict_rows = [("", escape_tsv(src), escape_tsv(tr)) for src, tr in data_pairs(code)]
        take(dict_rows)
        take(prev_rows[code])
        out_dir = os.path.join(LOCALES_DIR, code)
        os.makedirs(out_dir, exist_ok=True)
        with open(os.path.join(out_dir, "texturecraft.tsv"), "w", encoding="utf-8") as f:
            f.write("# TextureCraft app catalog (HM merged): craft-i18n rows first,\n"
                    "# then HM data-driven label rows, then previous HM rows (gap fill).\n"
                    "# Columns: context<TAB>English source<TAB>translation.\n"
                    "# Regenerate with: python3 scripts/gen_i18n_tsv.py\n")
            for ctx, src, tr in merged:
                f.write(f"{ctx}\t{src}\t{tr}\n")
        shutil.copyfile(ci_com, os.path.join(out_dir, "common.tsv"))
        print(f"  {code}: {len(merged)} rows (craft-i18n {len(ci_rows)} + dialog {len(dialog_rows)} + plural {len(plural_rows)} + dict {len(dict_rows)} + prev {len(prev_rows[code])} before dedupe)")
        grand += len(merged)
    print(f"\nTotal: {grand} app rows across {len(CI_LOCALES)} locales; common.tsv copied for each")
    return 0

if __name__ == "__main__":
    sys.exit(main())
