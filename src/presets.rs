//! Presets propios para ReTerraForged, además de los del mod: «Predeterminado» con unos cuantos ajustes cambiados.
//! Los «Fun» son experimentos: mundos raros a propósito.

use crate::i18n::tr;
use crate::util::*;
use serde_json::{json, Map, Value};

pub struct Own {
    pub id: &'static str,
    pub name: fn() -> &'static str,
    set: &'static [(&'static str, V)],
}

enum V {
    N(f64),
    I(i64),
    B(bool),
    E(&'static str),
}
use V::*;

impl Own {
    pub fn values(&self) -> impl Iterator<Item = (&'static str, Value)> + '_ {
        self.set.iter().map(|(k, v)| {
            (*k, match v {
                N(n) => json!(n),
                I(n) => json!(n),
                B(b) => json!(b),
                E(e) => json!(e),
            })
        })
    }
}

/// Los ids propios empiezan así; para el mod son «default» con valores encima.
pub const PREFIX: &str = "mcst:";

/// Los que guarda el usuario: valen para todos sus servidores.
pub const MINE: &str = "mine:";

/// Uno guardado. Los de antes de la 4.14 no llevan semilla.
pub struct Mine {
    pub name: String,
    pub values: Map<String, Value>,
    pub seed: Option<String>,
}

pub fn mine() -> Vec<Mine> {
    let t = std::fs::read_to_string(app_dir().join("rtf-presets.json")).unwrap_or_default();
    let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
    v.as_array().into_iter().flatten()
        .filter_map(|p| Some(Mine { name: p["name"].as_str()?.to_string(), values: p["values"].as_object()?.clone(), seed: p["seed"].as_str().map(String::from) }))
        .collect()
}

/// Guarda (o cambia) uno; sin valores, lo borra.
pub fn set_mine(name: &str, values: Option<(&Map<String, Value>, &str)>) -> Res<()> {
    let mut all = mine();
    match (all.iter().position(|p| p.name == name), values) {
        (Some(i), Some((v, seed))) => (all[i].values, all[i].seed) = (v.clone(), Some(seed.to_string())),
        (None, Some((v, seed))) => all.push(Mine { name: name.to_string(), values: v.clone(), seed: Some(seed.to_string()) }),
        (Some(i), None) => {
            all.remove(i);
        }
        (None, None) => {}
    }
    let v: Vec<Value> = all
        .into_iter()
        .map(|p| {
            let mut v = json!({"name": p.name, "values": p.values});
            if let Some(seed) = p.seed {
                v["seed"] = json!(seed);
            }
            v
        })
        .collect();
    let f = app_dir().join("rtf-presets.json");
    let tmp = f.with_extension("tmp");
    std::fs::create_dir_all(app_dir()).ctx(tr("no pude crear la carpeta"))?;
    std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).ctx(tr("no pude guardar el preset"))?;
    std::fs::rename(&tmp, &f).ctx(tr("no pude guardar el preset"))
}

pub static ALL: [Own; 22] = [
    Own { id: "mcst:frozenFjords", name: || tr("Fiordos helados"), set: &[
        ("climate.temperature.max", N(0.35)), ("climate.temperature.bias", N(-0.3)), ("climate.snowyTundra", N(0.8)),
        ("terrain.mountains.weight", N(7.0)), ("terrain.mountains.verticalScale", N(1.2)), ("world.properties.worldHeight", I(384)),
        ("rivers.riverCount", I(12)), ("rivers.valleyWidth", N(1.4)), ("rivers.valleySlope", I(75)), ("rivers.gorgeChance", N(0.8)),
        ("island.enableArchipelago", B(true)), ("island.islandDensity", N(0.5)), ("miscellaneous.snowLine.enabled", B(true)), ("miscellaneous.snowLine.height", I(120)),
    ] },
    Own { id: "mcst:sunnyCoasts", name: || tr("Costas soleadas"), set: &[
        ("climate.temperature.min", N(0.45)), ("climate.temperature.max", N(0.85)), ("climate.moisture.max", N(0.65)), ("climate.warmRainforestOceans", B(true)),
        ("world.continent.continentScale", I(1800)), ("terrain.hills.weight", N(5.0)), ("terrain.mountains.weight", N(1.5)), ("terrain.volcano.weight", N(1.5)),
        ("island.enableArchipelago", B(true)), ("island.islandDensity", N(0.6)), ("island.beachCoverage", N(0.9)),
    ] },
    Own { id: "mcst:endlessSavanna", name: || tr("Sabana eterna"), set: &[
        ("climate.temperature.min", N(0.6)), ("climate.temperature.max", N(0.9)), ("climate.moisture.min", N(0.05)), ("climate.moisture.max", N(0.45)),
        ("terrain.plains.weight", N(4.0)), ("terrain.steppe.weight", N(5.0)), ("terrain.mountains.weight", N(0.8)), ("terrain.volcano.weight", N(1.0)),
        ("miscellaneous.grassDensity", N(1.8)), ("miscellaneous.treeDensity", N(0.6)),
    ] },
    Own { id: "mcst:ringOfFire", name: || tr("Cinturón de fuego"), set: &[
        ("terrain.volcano.weight", N(10.0)), ("terrain.volcano.verticalScale", N(1.2)), ("terrain.mountains.weight", N(4.0)), ("miscellaneous.volcanoBiomeUsage", N(1.0)),
        ("island.enableArchipelago", B(true)), ("island.islandDensity", N(0.7)), ("island.volcanoChance", N(0.8)), ("world.continent.continentScale", I(2200)),
    ] },
    Own { id: "mcst:alpineValleys", name: || tr("Valles alpinos"), set: &[
        ("world.properties.worldHeight", I(448)), ("terrain.mountains.weight", N(8.0)), ("terrain.mountains.verticalScale", N(1.5)), ("terrain.dales.weight", N(4.0)),
        ("rivers.valleyWidth", N(2.2)), ("rivers.valleyFollowsMeanders", B(true)), ("rivers.lakes.chance", N(0.6)),
        ("miscellaneous.snowLine.enabled", B(true)), ("miscellaneous.snowLine.height", I(180)), ("miscellaneous.snowLine.variation", I(20)), ("miscellaneous.snowLine.peakDepth", I(5)),
    ] },
    Own { id: "mcst:deepJungle", name: || tr("Selva profunda"), set: &[
        ("climate.temperature.min", N(0.7)), ("climate.moisture.min", N(0.7)), ("climate.warmRainforestOceans", B(true)), ("climate.swampBasins", N(0.12)),
        ("rivers.riverCount", I(14)), ("miscellaneous.treeDensity", N(1.7)), ("miscellaneous.plantDensity", N(2.0)), ("miscellaneous.grassDensity", N(1.6)),
    ] },
    Own { id: "mcst:canyonDesert", name: || tr("Desierto de cañones"), set: &[
        ("climate.temperature.min", N(0.8)), ("climate.moisture.max", N(0.22)), ("climate.badlands", N(0.8)), ("terrain.badlands.weight", N(8.0)), ("terrain.plateau.weight", N(7.0)),
        ("rivers.riverCount", I(6)), ("rivers.gorgeChance", N(0.95)), ("rivers.valleySlope", I(85)), ("miscellaneous.desertPlantDensity", N(1.7)),
    ] },
    Own { id: "mcst:pangaea", name: || tr("Pangea"), set: &[
        ("world.continent.continentType", E("SINGLE")), ("world.continent.continentScale", I(8000)), ("terrain.general.terrainRegionSize", I(2000)),
        ("climate.biomeShape.biomeSize", I(400)), ("rivers.riverCount", I(16)), ("rivers.lakes.chance", N(0.45)),
    ] },
    Own { id: "mcst:lakelands", name: || tr("Tierra de lagos"), set: &[
        ("rivers.lakes.chance", N(1.0)), ("rivers.lakes.separateChance", N(0.6)), ("rivers.lakes.sizeMin", I(100)), ("rivers.lakes.sizeMax", I(280)),
        ("rivers.riverCount", I(12)), ("rivers.wetlands.chance", N(0.8)), ("terrain.mountains.weight", N(1.2)), ("climate.forests", N(0.9)),
    ] },
    Own { id: "mcst:poleToPole", name: || tr("De polo a polo"), set: &[
        ("climate.latitude", E("POLES")), ("climate.latitudeSize", I(8000)), ("climate.latitudeStrength", N(0.9)), ("climate.snowyTundra", N(0.7)), ("climate.biomeShape.biomeSize", I(300)),
    ] },
    Own { id: "mcst:funNeedles", name: || tr("Fun · Agujas al cielo"), set: &[
        ("world.properties.worldHeight", I(1024)), ("terrain.mountains.weight", N(10.0)), ("terrain.mountains.verticalScale", N(6.0)), ("terrain.mountains.horizontalScale", N(0.35)),
        ("terrain.torridonian.verticalScale", N(4.0)), ("terrain.volcano.verticalScale", N(4.0)), ("terrain.general.globalVerticalScale", N(1.0)), ("filters.smoothing.iterations", I(0)),
    ] },
    Own { id: "mcst:funSwissCheese", name: || tr("Fun · Queso suizo"), set: &[
        ("caves.entranceCaveProbability", N(1.0)), ("caves.caveCarverProbability", N(0.9)), ("caves.deepCaveCarverProbability", N(0.9)), ("caves.ravineCarverProbability", N(0.6)),
    ] },
    Own { id: "mcst:funPocketWorld", name: || tr("Fun · Mundo de bolsillo"), set: &[
        ("world.continent.continentScale", I(250)), ("climate.biomeShape.biomeSize", I(50)), ("terrain.general.terrainRegionSize", I(125)), ("terrain.general.terrainSize", N(0.25)), ("rivers.riverCount", I(4)),
    ] },
    Own { id: "mcst:funGiants", name: || tr("Fun · Tierra de gigantes"), set: &[
        ("world.properties.worldHeight", I(1024)), ("terrain.general.terrainSize", N(4.0)), ("terrain.general.terrainRegionSize", I(5000)),
        ("world.continent.continentScale", I(10000)), ("climate.biomeShape.biomeSize", I(1500)), ("rivers.mainRivers.bedWidth", I(80)), ("rivers.mainRivers.bankWidth", I(150)), ("rivers.mainRivers.bedDepth", I(20)),
    ] },
    Own { id: "mcst:funPancake", name: || tr("Fun · Tortilla"), set: &[
        ("terrain.general.globalVerticalScale", N(0.01)), ("rivers.riverCount", I(0)), ("rivers.lakes.chance", N(0.0)), ("rivers.wetlands.chance", N(0.0)), ("climate.altitudeBiomes", I(0)),
    ] },
    Own { id: "mcst:funRiverMaze", name: || tr("Fun · Laberinto de ríos"), set: &[
        ("rivers.riverCount", I(30)), ("rivers.branchAmount", N(3.0)), ("rivers.connectedRivers", I(3)), ("rivers.gorgeChance", N(0.95)), ("rivers.valleyWidth", N(0.5)), ("rivers.valleySlope", I(90)),
    ] },
    Own { id: "mcst:funVolcanoes", name: || tr("Fun · El suelo es lava"), set: &[
        ("terrain.volcano.weight", N(10.0)), ("terrain.volcano.verticalScale", N(2.0)), ("terrain.steppe.weight", N(0.0)), ("terrain.plains.weight", N(0.0)), ("terrain.hills.weight", N(0.0)),
        ("terrain.dales.weight", N(0.0)), ("terrain.plateau.weight", N(0.0)), ("terrain.badlands.weight", N(0.0)), ("terrain.torridonian.weight", N(0.0)), ("terrain.mountains.weight", N(0.5)),
        ("world.properties.worldHeight", I(512)), ("miscellaneous.volcanoBiomeUsage", N(1.0)), ("world.properties.lavaLevel", I(20)),
    ] },
    Own { id: "mcst:funDiamonds", name: || tr("Fun · Continentes en rombo"), set: &[
        ("world.continent.continentType", E("MULTI")), ("world.continent.continentShape", E("MANHATTAN")), ("world.continent.continentScale", I(1200)),
        ("world.continent.continentNoiseOctaves", I(1)), ("world.continent.continentNoiseGain", N(0.0)), ("world.continent.continentJitter", N(0.5)),
    ] },
    Own { id: "mcst:funOvergrown", name: || tr("Fun · La jungla te come"), set: &[
        ("climate.forests", N(1.0)), ("miscellaneous.treeDensity", N(2.0)), ("miscellaneous.plantDensity", N(3.0)), ("miscellaneous.grassDensity", N(3.0)), ("miscellaneous.treeVariety", N(1.0)), ("climate.moisture.min", N(0.5)),
    ] },
    Own { id: "mcst:funBlender", name: || tr("Fun · Licuadora de biomas"), set: &[
        ("climate.biomeShape.biomeSize", I(50)), ("climate.biomeShape.macroNoiseSize", I(1)), ("climate.biomeShape.biomeWarpScale", I(40)), ("climate.biomeShape.biomeWarpStrength", I(500)),
        ("climate.biomeEdgeShape.strength", I(300)), ("climate.temperature.scale", I(1)), ("climate.moisture.scale", I(1)), ("terrain.general.terrainRegionSize", I(150)),
    ] },
    Own { id: "mcst:funMushrooms", name: || tr("Fun · Reino champiñón"), set: &[
        ("world.continent.continentSkipping", N(0.9)), ("world.properties.spawnType", E("ISLANDS")), ("island.enableArchipelago", B(true)), ("island.islandDensity", N(1.0)),
        ("island.mushroomIslands", N(0.1)), ("island.islandSize", N(350.0)),
    ] },
    Own { id: "mcst:funIceAndFire", name: || tr("Fun · Hielo y fuego"), set: &[
        ("climate.temperature.scale", I(2)), ("climate.temperature.falloff", I(10)), ("climate.temperature.max", N(1.0)), ("climate.temperature.bias", N(0.0)), ("climate.snowyTundra", N(1.0)),
        ("climate.badlands", N(1.0)), ("terrain.volcano.weight", N(8.0)), ("terrain.badlands.weight", N(5.0)),
    ] },
];
