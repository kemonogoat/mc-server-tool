package mcst.bridge;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.mojang.serialization.Codec;
import com.mojang.serialization.JsonOps;
import java.awt.Color;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderGetter;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.RegistryLayer;
import net.minecraft.util.StringRepresentable;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.dimension.LevelStem;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.neoforged.fml.ModList;
import raccoonman.reterraforged.client.gui.screen.presetconfig.BuiltinPresets;
import raccoonman.reterraforged.client.gui.screen.presetconfig.RenderMode;
import raccoonman.reterraforged.concurrent.cache.CacheManager;
import raccoonman.reterraforged.config.PerformanceConfig;
import raccoonman.reterraforged.data.worldgen.PresetExport;
import raccoonman.reterraforged.data.worldgen.preset.settings.Preset;
import raccoonman.reterraforged.data.worldgen.preset.settings.WorldSettings;
import raccoonman.reterraforged.registries.RTFRegistries;
import raccoonman.reterraforged.world.worldgen.GeneratorContext;
import raccoonman.reterraforged.world.worldgen.cell.Cell;
import raccoonman.reterraforged.world.worldgen.cell.heightmap.Heightmap;
import raccoonman.reterraforged.world.worldgen.cell.heightmap.Levels;
import raccoonman.reterraforged.world.worldgen.densityfunction.CellSampler;
import raccoonman.reterraforged.world.worldgen.densityfunction.tile.Tile;
import raccoonman.reterraforged.world.worldgen.noise.module.Noise;
import raccoonman.reterraforged.world.worldgen.noise.NoiseUtil;

/** Lo que hace el editor de presets de ReTerraForged (vista previa y exportar), sin pantalla. */
final class RtfService implements Bridge.Handler {
    private final MinecraftServer server;
    private final RegistryAccess.Frozen registries;

    RtfService(MinecraftServer server) {
        this.server = server;
        this.registries = server.registries().getAccessForLoading(RegistryLayer.DIMENSIONS);
    }

    @Override
    public Bridge.Reply handle(String op, JsonObject req) throws Exception {
        return switch (op) {
            case "hello" -> hello(req);
            case "render" -> render(req);
            case "export" -> export(req);
            case "check" -> check(req);
            default -> throw new IllegalArgumentException("operación desconocida: " + op);
        };
    }

    private static Preset decode(JsonElement json) {
        return Preset.DIRECT_CODEC.parse(JsonOps.INSTANCE, json).getOrThrow();
    }

    private static JsonElement encode(Preset preset) {
        return Preset.DIRECT_CODEC.encodeStart(JsonOps.INSTANCE, preset).getOrThrow();
    }

    // ── hello: versión, presets incluidos, nombres JSON de los enums y conjuntos de estructuras ──
    private Bridge.Reply hello(JsonObject req) throws Exception {
        JsonObject o = Bridge.ok();
        o.addProperty("rtf", ModList.get().getModContainerById("reterraforged").map(c -> c.getModInfo().getVersion().toString()).orElse("?"));
        o.addProperty("seed", server.getWorldData().worldGenOptions().seed());
        JsonArray presets = new JsonArray();
        for (BuiltinPresets.Builtin b : BuiltinPresets.ALL) {
            JsonObject p = new JsonObject();
            p.addProperty("id", b.id());
            p.addProperty("name", b.nameKey());
            p.addProperty("description", b.descriptionKey());
            Preset made = b.factory().get();
            if (req.has("paths")) {
                p.add("values", values(made, req.getAsJsonArray("paths")));
            }
            presets.add(p);
        }
        o.add("presets", presets);

        JsonObject enums = new JsonObject();
        if (req.has("enums")) {
            ClassLoader loader = Preset.class.getClassLoader();
            for (JsonElement e : req.getAsJsonArray("enums")) {
                Class<?> cls = Class.forName(e.getAsString(), true, loader);
                JsonObject values = new JsonObject();
                Codec<Object> codec = null;
                try {
                    @SuppressWarnings("unchecked")
                    Codec<Object> c = (Codec<Object>) cls.getField("CODEC").get(null);
                    codec = c;
                } catch (NoSuchFieldException ignored) {
                }
                for (Object k : cls.getEnumConstants()) {
                    String json;
                    if (codec != null) {
                        json = codec.encodeStart(JsonOps.INSTANCE, k).getOrThrow().getAsString();
                    } else if (k instanceof StringRepresentable s) {
                        json = s.getSerializedName();
                    } else {
                        json = ((Enum<?>) k).name();
                    }
                    values.addProperty(((Enum<?>) k).name(), json);
                }
                enums.add(e.getAsString(), values);
            }
        }
        o.add("enums", enums);

        // como StructureSettingsPage: los conjuntos del mundo normal con colocación aleatoria
        Set<Holder<Biome>> overworld = null;
        try {
            overworld = server.registryAccess().registryOrThrow(Registries.LEVEL_STEM).getOrThrow(LevelStem.OVERWORLD).generator().getBiomeSource().possibleBiomes();
        } catch (RuntimeException ignored) {
        }
        JsonArray sets = new JsonArray();
        for (Holder.Reference<StructureSet> holder : registries.lookupOrThrow(Registries.STRUCTURE_SET).listElements().toList()) {
            if (!(holder.value().placement() instanceof RandomSpreadStructurePlacement placement) || !inOverworld(overworld, holder.value())) {
                continue;
            }
            JsonObject s = new JsonObject();
            s.addProperty("id", holder.key().location().toString());
            s.addProperty("spacing", placement.spacing());
            s.addProperty("separation", placement.separation());
            // salt() es protegido: se lee del JSON de la colocación
            JsonElement pj = net.minecraft.world.level.levelgen.structure.placement.StructurePlacement.CODEC.encodeStart(net.minecraft.resources.RegistryOps.create(JsonOps.INSTANCE, registries), placement).getOrThrow();
            s.addProperty("salt", pj.getAsJsonObject().get("salt").getAsInt());
            sets.add(s);
        }
        o.add("structures", sets);
        return new Bridge.Reply(o, null);
    }

    /**
     * Los valores del preset por ruta de campos de Java («world.continent.continentScale»), que es
     * lo que tocan las páginas del editor. Los enums van por su nombre de Java.
     */
    static JsonObject values(Preset preset, JsonArray paths) {
        JsonObject out = new JsonObject();
        for (JsonElement e : paths) {
            String path = e.getAsString();
            try {
                Object v = preset;
                for (String part : path.split("\\.")) {
                    v = member(v, part);
                }
                if (v instanceof Boolean b) {
                    out.addProperty(path, b);
                } else if (v instanceof Number n) {
                    out.addProperty(path, n);
                } else if (v instanceof Enum<?> en) {
                    out.addProperty(path, en.name());
                }
            } catch (ReflectiveOperationException | RuntimeException ignored) {
            }
        }
        JsonObject structures = new JsonObject();
        preset.structures().entries.forEach((key, entry) -> {
            JsonObject s = new JsonObject();
            s.addProperty("spacing", entry.spacing);
            s.addProperty("separation", entry.separation);
            s.addProperty("salt", entry.salt);
            s.addProperty("disabled", entry.disabled);
            structures.add(key.location().toString(), s);
        });
        out.add("structures", structures);
        return out;
    }

    /** Pone los valores en el preset, como haría el editor, y lo pasa por el códec (límites y migraciones). */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static Preset apply(Preset preset, JsonObject values) throws ReflectiveOperationException {
        for (Map.Entry<String, JsonElement> e : values.entrySet()) {
            if (e.getKey().equals("structures")) {
                for (Map.Entry<String, JsonElement> s : e.getValue().getAsJsonObject().entrySet()) {
                    JsonObject o = s.getValue().getAsJsonObject();
                    preset.structures().entries.put(
                        ResourceKey.create(Registries.STRUCTURE_SET, net.minecraft.resources.ResourceLocation.parse(s.getKey())),
                        new raccoonman.reterraforged.data.worldgen.preset.settings.StructureSettings.StructureSetEntry(
                            o.get("spacing").getAsInt(), o.get("separation").getAsInt(), o.get("salt").getAsInt(), o.get("disabled").getAsBoolean()
                        )
                    );
                }
                continue;
            }
            String[] parts = e.getKey().split("\\.");
            Object owner = preset;
            for (int i = 0; i < parts.length - 1; i++) {
                owner = member(owner, parts[i]);
            }
            java.lang.reflect.Field field = owner.getClass().getField(parts[parts.length - 1]);
            Class<?> type = field.getType();
            JsonElement v = e.getValue();
            if (type == boolean.class) {
                field.setBoolean(owner, v.getAsBoolean());
            } else if (type == int.class) {
                field.setInt(owner, Math.round(v.getAsFloat()));
            } else if (type == float.class) {
                field.setFloat(owner, v.getAsFloat());
            } else if (type == double.class) {
                field.setDouble(owner, v.getAsDouble());
            } else if (type == long.class) {
                field.setLong(owner, v.getAsLong());
            } else if (type.isEnum()) {
                field.set(owner, Enum.valueOf((Class) type, v.getAsString()));
            }
        }
        return decode(encode(preset));
    }

    /** El preset de una petición: «base» (id de uno incluido o su JSON) más «values». */
    static Preset presetOf(JsonObject req) throws ReflectiveOperationException {
        Preset preset = null;
        JsonElement base = req.get("base");
        if (base == null || base.isJsonPrimitive()) {
            String id = base == null ? "default" : base.getAsString();
            for (BuiltinPresets.Builtin b : BuiltinPresets.ALL) {
                if (b.id().equals(id)) {
                    preset = b.factory().get();
                }
            }
            if (preset == null) {
                throw new IllegalArgumentException("no hay un preset llamado " + id);
            }
        } else {
            preset = decode(base);
        }
        return req.has("values") ? apply(preset, req.getAsJsonObject("values")) : preset;
    }

    private static Object member(Object o, String name) throws ReflectiveOperationException {
        try {
            return o.getClass().getField(name).get(o);
        } catch (NoSuchFieldException e) {
            return o.getClass().getMethod(name).invoke(o);
        }
    }

    private static boolean inOverworld(Set<Holder<Biome>> overworld, StructureSet set) {
        if (overworld == null) {
            return true;
        }
        for (StructureSet.StructureSelectionEntry entry : set.structures()) {
            Structure structure = entry.structure().value();
            for (Holder<Biome> biome : structure.biomes()) {
                if (overworld.contains(biome)) {
                    return true;
                }
            }
        }
        return false;
    }

    // ── check: el preset que guardaría el juego (con límites y migraciones aplicados) ──
    private Bridge.Reply check(JsonObject req) throws Exception {
        JsonObject o = Bridge.ok();
        Preset preset = presetOf(req);
        o.add("preset", encode(preset));
        if (req.has("paths")) {
            o.add("values", values(preset, req.getAsJsonArray("paths")));
        }
        return new Bridge.Reply(o, null);
    }

    // ── render: lo mismo que PresetEditorPage.Preview.draw ──
    private Bridge.Reply render(JsonObject req) throws Exception {
        long started = System.nanoTime();
        Preset edited = presetOf(req);
        long worldSeed = req.get("seed").getAsLong();
        RenderMode mode = RenderMode.valueOf(req.has("mode") ? req.get("mode").getAsString() : "BIOME_TYPE");
        int centerX = req.has("x") ? req.get("x").getAsInt() : 0;
        int centerZ = req.has("z") ? req.get("z").getAsInt() : 0;
        int zoom = req.has("zoom") ? Math.max(1, req.get("zoom").getAsInt()) : 25;
        int tileSize = req.has("tile") ? req.get("tile").getAsInt() : 4;

        if (req.has("clear") && req.get("clear").getAsBoolean()) {
            CacheManager.clear();
        }
        HolderLookup.Provider provider = edited.buildPatch(registries);
        HolderGetter<Noise> noises = provider.lookupOrThrow(RTFRegistries.NOISE);
        Preset preset = provider.lookupOrThrow(RTFRegistries.PRESET).getOrThrow(Preset.KEY).value();
        WorldSettings.Properties properties = preset.world().properties;
        int seed = GeneratorContext.terrainSeed(worldSeed, preset);
        GeneratorContext ctx = GeneratorContext.makeUncached(preset, noises, seed, tileSize, 0, PerformanceConfig.makeDefault().batchCount());
        Tile tile = ctx.generator.generateZoomed((float) centerX, (float) centerZ, (float) zoom, false).join();
        Levels levels = new Levels(properties.terrainScaler(), properties.seaLevel);
        int topY = properties.worldHeight - 1;
        Heightmap heightmap = ctx.generator.getHeightmap();
        Climate.ParameterList<Holder<Biome>> table = mode == RenderMode.BIOMES ? biomeTable() : null;

        int width = tile.getBlockSize().size();
        int n = width * width;
        ByteBuffer rgba = ByteBuffer.allocate(n * 4);
        byte[] terrainIdx = new byte[n];
        ByteBuffer biomeIdx = ByteBuffer.allocate(n * 2).order(ByteOrder.LITTLE_ENDIAN);
        ByteBuffer heights = ByteBuffer.allocate(n * 2).order(ByteOrder.LITTLE_ENDIAN);
        List<String> terrains = new ArrayList<>();
        Map<String, Integer> terrainIds = new HashMap<>();
        List<String> biomes = new ArrayList<>();
        Map<String, Integer> biomeIds = new HashMap<>();
        long land = 0;
        long mountains = 0;
        for (int z = 0; z < width; z++) {
            for (int x = 0; x < width; x++) {
                Cell cell = tile.lookup(x, z);
                int abgr;
                String biomeName;
                if (table != null) {
                    ResourceKey<Biome> key = biome(table, heightmap, cell);
                    abgr = biomesColor(cell, levels, topY, key);
                    biomeName = cell.height >= levels.water ? key.location().toString() : vanillaName(cell);
                } else {
                    abgr = mode.getColor(cell, levels, topY);
                    biomeName = vanillaName(cell);
                }
                int i = z * width + x;
                // RenderMode devuelve ABGR (formato de NativeImage); aquí va RGBA
                rgba.put(i * 4, (byte) (abgr & 0xFF));
                rgba.put(i * 4 + 1, (byte) (abgr >> 8 & 0xFF));
                rgba.put(i * 4 + 2, (byte) (abgr >> 16 & 0xFF));
                rgba.put(i * 4 + 3, (byte) 0xFF);
                String terrain = cell.terrain.isRiver() ? "river" : cell.terrain.getName().toLowerCase();
                terrainIdx[i] = (byte) (int) terrainIds.computeIfAbsent(terrain, k -> {
                    terrains.add(k);
                    return terrains.size() - 1;
                });
                biomeIdx.putShort(i * 2, (short) (int) biomeIds.computeIfAbsent(biomeName, k -> {
                    biomes.add(k);
                    return biomes.size() - 1;
                }));
                heights.putShort(i * 2, (short) levels.scale(cell.height));
                if (cell.height >= levels.water) {
                    land++;
                    if (cell.terrain.isMountain()) {
                        mountains++;
                    }
                }
            }
        }
        JsonObject o = Bridge.ok();
        o.addProperty("size", width);
        o.addProperty("zoom", zoom);
        o.addProperty("x", centerX);
        o.addProperty("z", centerZ);
        o.addProperty("topY", topY);
        o.addProperty("seaLevel", properties.seaLevel);
        o.addProperty("land", (double) land / n);
        o.addProperty("mountains", land == 0 ? 0.0 : (double) mountains / land);
        JsonArray spawn = spawn(preset, ctx, heightmap, levels);
        if (spawn != null) {
            o.add("spawn", spawn);
        }
        o.addProperty("ms", (System.nanoTime() - started) / 1_000_000);
        JsonArray t = new JsonArray();
        terrains.forEach(t::add);
        o.add("terrains", t);
        JsonArray b = new JsonArray();
        biomes.forEach(b::add);
        o.add("biomes", b);
        byte[] payload = new byte[n * 4 + n + n * 2 + n * 2];
        System.arraycopy(rgba.array(), 0, payload, 0, n * 4);
        System.arraycopy(terrainIdx, 0, payload, n * 4, n);
        System.arraycopy(biomeIdx.array(), 0, payload, n * 5, n * 2);
        System.arraycopy(heights.array(), 0, payload, n * 7, n * 2);
        return new Bridge.Reply(o, payload);
    }

    /** La tierra más cercana a donde ReTerraForged empieza a buscar el punto de aparición. */
    private static JsonArray spawn(Preset preset, GeneratorContext ctx, Heightmap heightmap, Levels levels) {
        try {
            net.minecraft.core.BlockPos c = preset.world().properties.spawnType.getSearchCenter(ctx);
            int[] at = {c.getX(), c.getZ()};
            Cell cell = new Cell();
            search:
            for (int radius = 0; radius <= 8192; radius += radius < 1024 ? 64 : 256) {
                int steps = Math.max(1, Math.min(64, radius / 32));
                for (int i = 0; i < steps; i++) {
                    double a = Math.PI * 2 * i / steps;
                    int x = c.getX() + (int) (Math.cos(a) * radius);
                    int z = c.getZ() + (int) (Math.sin(a) * radius);
                    heightmap.apply(cell, x, z, false);
                    if (cell.height > levels.water) {
                        at = new int[] {x, z};
                        break search;
                    }
                }
            }
            JsonArray out = new JsonArray();
            out.add(at[0]);
            out.add(at[1]);
            return out;
        } catch (RuntimeException | LinkageError e) {
            // otra versión del mod: el mapa sale igual, sin punto propuesto
            return null;
        }
    }

    // PresetEditorPage.getBiomeName
    private static String vanillaName(Cell cell) {
        String terrain = cell.terrain.getName().toLowerCase();
        if (terrain.contains("ocean")) {
            if (cell.temperature < 0.3F) {
                return "cold_" + terrain;
            }
            return cell.temperature > 0.6F ? "warm_" + terrain : terrain;
        }
        return terrain.contains("river") ? "river" : cell.biome.name().toLowerCase();
    }

    // ── el modo BIOMES: PreviewBiomes es privado del paquete del editor, así que va copiado ──
    private Climate.ParameterList<Holder<Biome>> biomeTable() {
        return registries.lookup(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
            .flatMap(l -> l.get(MultiNoiseBiomeSourceParameterLists.OVERWORLD))
            .map(h -> ((MultiNoiseBiomeSourceParameterList) h.value()).parameters())
            .orElse(null);
    }

    private static ResourceKey<Biome> biome(Climate.ParameterList<Holder<Biome>> table, Heightmap heightmap, Cell cell) {
        Climate.TargetPoint target = Climate.target(
            cell.temperature,
            cell.moisture,
            CellSampler.Field.CONTINENT.read(cell, heightmap),
            CellSampler.Field.EROSION.read(cell, heightmap),
            0.0F,
            CellSampler.Field.WEIRDNESS.read(cell, heightmap)
        );
        return table.findValue(target).unwrapKey().orElse(Biomes.PLAINS);
    }

    private static int biomesColor(Cell cell, Levels levels, int topY, ResourceKey<Biome> biome) {
        int y = levels.scale(cell.height);
        if (y > topY) {
            return abgr(230, 30, 200);
        }
        if (cell.height < levels.water) {
            float depth = (levels.water - cell.height) * (float) levels.worldHeight;
            float t = NoiseUtil.clamp(depth / 112.0F, 0.0F, 1.0F);
            return abgr((int) NoiseUtil.lerp(48.0F, 18.0F, t), (int) NoiseUtil.lerp(150.0F, 70.0F, t), (int) NoiseUtil.lerp(210.0F, 150.0F, t));
        }
        Color color = new Color(biomeColor(biome));
        float[] hsb = Color.RGBtoHSB(color.getRed(), color.getGreen(), color.getBlue(), new float[3]);
        float elevation = NoiseUtil.clamp((float) (y - levels.waterLevel) / (float) Math.max(1, topY - levels.waterLevel), 0.0F, 1.0F);
        int argb = Color.HSBtoRGB(hsb[0], hsb[1], NoiseUtil.clamp(hsb[2] * (0.85F + 0.15F * elevation), 0.0F, 1.0F));
        return abgr(argb >> 16 & 0xFF, argb >> 8 & 0xFF, argb & 0xFF);
    }

    private static int abgr(int r, int g, int b) {
        return r + (g << 8) + (b << 16) + 0xFF000000;
    }

    private static final Map<String, Integer> BIOME_COLORS = Map.ofEntries(
        Map.entry("plains", 9286496), Map.entry("sunflower_plains", 11918216), Map.entry("snowy_plains", 15791352),
        Map.entry("ice_spikes", 11853020), Map.entry("desert", 16421912), Map.entry("swamp", 522674),
        Map.entry("mangrove_swamp", 2935950), Map.entry("forest", 353825), Map.entry("flower_forest", 2985545),
        Map.entry("birch_forest", 3175492), Map.entry("dark_forest", 4215066), Map.entry("old_growth_birch_forest", 5807212),
        Map.entry("old_growth_pine_taiga", 5858897), Map.entry("old_growth_spruce_taiga", 8490617), Map.entry("taiga", 747097),
        Map.entry("snowy_taiga", 3233098), Map.entry("savanna", 12431967), Map.entry("savanna_plateau", 10984804),
        Map.entry("windswept_hills", 6316128), Map.entry("windswept_gravelly_hills", 8947848), Map.entry("windswept_forest", 5271632),
        Map.entry("windswept_savanna", 15063687), Map.entry("jungle", 5470985), Map.entry("sparse_jungle", 6458135),
        Map.entry("bamboo_jungle", 7769620), Map.entry("badlands", 14238997), Map.entry("eroded_badlands", 16739645),
        Map.entry("wooded_badlands", 11573093), Map.entry("meadow", 6333509), Map.entry("cherry_grove", 16758741),
        Map.entry("grove", 4682348), Map.entry("snowy_slopes", 12895428), Map.entry("frozen_peaks", 10526975),
        Map.entry("jagged_peaks", 14474440), Map.entry("stony_peaks", 8097652), Map.entry("stony_shore", 10658436),
        Map.entry("beach", 16440917), Map.entry("snowy_beach", 16445632), Map.entry("mushroom_fields", 16711935),
        Map.entry("river", 255), Map.entry("frozen_river", 10526975), Map.entry("ocean", 112), Map.entry("deep_ocean", 48),
        Map.entry("warm_ocean", 172), Map.entry("lukewarm_ocean", 144), Map.entry("deep_lukewarm_ocean", 64),
        Map.entry("cold_ocean", 2105456), Map.entry("deep_cold_ocean", 2105400), Map.entry("frozen_ocean", 7368918),
        Map.entry("deep_frozen_ocean", 4210832)
    );

    // biomas de otros mods (Terralith, BOP…): el color del vanilla que más se le parece por el nombre,
    // un poco más claro u oscuro según el bioma para que se distingan entre sí
    private static final String[][] LIKE = {
        {"amethyst", "#9a5cc6"}, {"lavender", "#b48ad8"}, {"orchid", "#c77fc4"}, {"moonlight", "#6f86c9"}, {"scarlet", "#b8322c"},
        {"painted", "#c46b3a"}, {"emerald", "#2fa86a"}, {"yellowstone", "#c9b04a"}, {"caldera", "#6b4f3f"}, {"haze", "#8fa6a0"},
        {"mirage", "#d9c48a"}, {"skylands", "#9fd6e8"}, {"alpha_islands", "#7cbd5a"}, {"warped", "#2f8f86"}, {"white", "#e6e2d6"},
        {"yosemite", "#8a8f72"}, {"bryce", "#d0703a"}, {"shield", "#4f7a4a"}, {"shrub", "#a6a352"}, {"brush", "#9c9a4e"},
        {"clearing", "#79b35c"}, {"lush", "#4fc24f"}, {"blooming", "#c9a3d6"}, {"maple", "#c8642e"}, {"autumn", "#c8642e"},
        {"siberian", "#3e6b55"}, {"wintry", "#cfe3e8"}, {"gravel", "#8c8580"}, {"spire", "#a49a84"}, {"chasm", "#7fb6d6"},
        {"mushroom", "mushroom_fields"}, {"cherry", "cherry_grove"}, {"blossom", "cherry_grove"}, {"sakura", "cherry_grove"},
        {"volcan", "#4a4644"}, {"basalt", "#4a4644"}, {"ash", "#5a5552"}, {"oasis", "#3fb59a"},
        {"mesa", "badlands"}, {"badland", "badlands"}, {"canyon", "badlands"}, {"desert", "desert"}, {"dune", "desert"}, {"sand", "desert"},
        {"savanna", "savanna"}, {"jungle", "jungle"}, {"tropic", "jungle"}, {"rainforest", "jungle"},
        {"mangrove", "mangrove_swamp"}, {"swamp", "swamp"}, {"marsh", "swamp"}, {"bog", "swamp"}, {"fen", "swamp"}, {"wetland", "swamp"},
        {"glacier", "ice_spikes"}, {"ice", "ice_spikes"}, {"frozen", "frozen_peaks"}, {"snow", "snowy_plains"}, {"tundra", "snowy_plains"}, {"arctic", "snowy_plains"},
        {"peak", "stony_peaks"}, {"mountain", "stony_peaks"}, {"alpine", "snowy_slopes"}, {"cliff", "stony_peaks"}, {"crag", "stony_peaks"},
        {"rock", "stony_peaks"}, {"stony", "stony_peaks"}, {"highland", "windswept_hills"}, {"hill", "windswept_hills"}, {"slope", "grove"},
        {"birch", "birch_forest"}, {"taiga", "taiga"}, {"spruce", "taiga"}, {"pine", "old_growth_pine_taiga"}, {"boreal", "taiga"}, {"conifer", "taiga"},
        {"dark", "dark_forest"}, {"forest", "forest"}, {"wood", "forest"}, {"grove", "grove"}, {"orchard", "flower_forest"}, {"flower", "flower_forest"},
        {"meadow", "meadow"}, {"plain", "plains"}, {"field", "plains"}, {"steppe", "savanna_plateau"}, {"prairie", "plains"}, {"grass", "plains"}, {"valley", "plains"},
        {"beach", "beach"}, {"shore", "stony_shore"}, {"coast", "beach"}, {"ocean", "ocean"}, {"sea", "ocean"}, {"lake", "river"}, {"river", "river"},
    };

    private static int biomeColor(ResourceKey<Biome> biome) {
        String name = biome.location().getPath();
        Integer color = BIOME_COLORS.get(name);
        if (color != null) {
            return color;
        }
        for (String[] like : LIKE) {
            if (name.contains(like[0])) {
                int base = like[1].startsWith("#") ? Integer.parseInt(like[1].substring(1), 16) : BIOME_COLORS.get(like[1]);
                float[] hsb = Color.RGBtoHSB(base >> 16 & 0xFF, base >> 8 & 0xFF, base & 0xFF, new float[3]);
                float shift = ((name.hashCode() >>> 3) % 21 - 10) / 100.0F;
                return Color.HSBtoRGB(hsb[0], hsb[1], NoiseUtil.clamp(hsb[2] + shift, 0.05F, 1.0F)) & 0xFFFFFF;
            }
        }
        // sin parecido: un tono propio sacado del nombre, nunca gris (el gris se lee como montaña)
        float hue = (name.hashCode() & 0xFFFF) / 65536.0F;
        return Color.HSBtoRGB(hue, 0.45F, 0.72F) & 0xFFFFFF;
    }

    // ── export: el datapack que el juego mete en el mundo al pulsar «Hecho» ──
    private Bridge.Reply export(JsonObject req) throws Exception {
        Preset preset = presetOf(req);
        Path out = Path.of(req.get("out").getAsString());
        Files.createDirectories(out.getParent());
        PresetExport.toZip(preset, req.get("name").getAsString(), registries, out);
        return new Bridge.Reply(Bridge.ok(), null);
    }
}
