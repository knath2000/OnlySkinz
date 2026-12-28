// Tests for merging mods into an overlay. No test framework: each check prints
// its own failure, and the process exits non-zero if any of them failed.
#include <cstdio>
#include <string>
#include <string_view>
#include <vector>
#include <wad/index.hpp>

using namespace lol;

namespace {

int failures = 0;

#define CHECK(condition)                                                                   \
    do {                                                                                   \
        if (!(condition)) {                                                                \
            std::fprintf(stderr, "%s:%d: %s: failed: %s\n", __FILE__, __LINE__, __func__, #condition); \
            ++failures;                                                                    \
        }                                                                                  \
    } while (0)

struct Entry {
    std::string_view path;
    std::string_view data;
};

auto mounted(fs::path relpath, std::vector<Entry> const& entries) -> wad::Mounted {
    auto result = wad::Mounted{};
    result.relpath = std::move(relpath);
    for (auto const& [path, data] : entries) {
        auto bytes = io::Bytes::from_vector(std::vector<char>(data.begin(), data.end()));
        result.archive.entries.insert_or_assign(hash::Xxh64::from_path(path), wad::EntryData::from_raw(bytes, 0));
    }
    return result;
}

auto index(std::string name, std::vector<wad::Mounted> wads) -> wad::Index {
    auto result = wad::Index{std::move(name)};
    for (auto& wad : wads) {
        auto mount_name = wad.name();
        result.mounts.emplace(std::move(mount_name), std::move(wad));
    }
    return result;
}

// Contents of one entry in the overlay, or "<missing>".
auto read(wad::Index const& overlay, std::string const& mount, std::string_view path) -> std::string {
    auto const* wad = overlay.find_by_mount_name(mount);
    if (!wad) return "<missing>";
    auto const entry = wad->archive.entries.find(hash::Xxh64::from_path(path));
    if (entry == wad->archive.entries.end()) return "<missing>";
    return {entry->second.bytes_data(), entry->second.bytes_size()};
}

auto game() -> wad::Index {
    return index("Game",
                 {
                     mounted("DATA/FINAL/Champions/Briar.wad.client", {{"briar/skin", "game"}, {"shared/fx", "game"}}),
                     mounted("DATA/FINAL/Champions/Viego.wad.client", {{"viego/skin", "game"}}),
                     mounted("DATA/FINAL/Maps/Shipping/Common.wad.client", {{"common/fx", "game"}, {"common/other", "game"}}),
                     mounted("DATA/FINAL/Maps/Shipping/Map11.wad.client", {{"map11/tree", "game"}, {"shared/fx", "game"}}),
                 });
}

// Viego ships a Common.wad.client, which the game keeps under Maps/Shipping.
auto viego() -> wad::Index {
    return index("viego",
                 {
                     mounted("WAD/Viego.wad.client", {{"viego/skin", "mod"}}),
                     mounted("WAD/Common.wad.client", {{"common/fx", "mod"}}),
                 });
}

// Briar only ships a champion WAD, but one of its entries is also in Map11.
auto briar() -> wad::Index {
    return index("briar", {mounted("WAD/Briar.wad.client", {{"briar/skin", "mod"}, {"shared/fx", "mod"}})});
}

auto map_wad_from_a_mod_survives_later_mods() -> void {
    auto const overlay = wad::Index::overlay_from_mods(game(), {viego(), briar()});
    CHECK(read(overlay, "common", "common/fx") == "mod");
    CHECK(read(overlay, "common", "common/other") == "game");
    CHECK(read(overlay, "viego", "viego/skin") == "mod");
    CHECK(read(overlay, "briar", "briar/skin") == "mod");
}

auto mod_order_does_not_change_which_wads_are_written() -> void {
    auto const first = wad::Index::overlay_from_mods(game(), {viego(), briar()});
    auto const last = wad::Index::overlay_from_mods(game(), {briar(), viego()});
    CHECK(first.mounts.size() == 3);
    CHECK(last.mounts.size() == 3);
}

auto champion_mod_does_not_pull_in_map_wads() -> void {
    auto const overlay = wad::Index::overlay_from_mods(game(), {briar()});
    CHECK(overlay.mounts.size() == 1);
    CHECK(read(overlay, "briar", "briar/skin") == "mod");
}

// The game refuses to mount two WADs that disagree about an entry they share.
auto entry_shared_with_another_wad_keeps_the_game_data() -> void {
    auto const overlay = wad::Index::overlay_from_mods(game(), {briar()});
    CHECK(read(overlay, "briar", "shared/fx") == "game");
}

// A minimal property bin: the magic, then each path behind its 16-bit length.
auto bin(std::vector<std::string_view> const& paths) -> std::string {
    auto result = std::string{"PROP"};
    for (auto path : paths) {
        result.push_back(static_cast<char>(path.size() & 0xFF));
        result.push_back(static_cast<char>(path.size() >> 8));
        result.append(path);
    }
    return result;
}

constexpr auto MESH = std::string_view{"ASSETS/Characters/Briar/Skins/Base/Briar_Base.skn"};
constexpr auto MOVED = std::string_view{"ASSETS/Characters/Briar/Skins/Base/Briar_Bas0.skn"};
constexpr auto MOVED_NEXT = std::string_view{"ASSETS/Characters/Briar/Skins/Base/Briar_Bas1.skn"};
constexpr auto TEXTURE = std::string_view{"ASSETS/Characters/Briar/Skins/Skin01/Body.tex"};

// Map11 also has Briar's default mesh, as the real game does.
auto game_with_shared_mesh(std::vector<Entry> const& extra_map_entries = {}) -> wad::Index {
    auto map_entries = std::vector<Entry>{{MESH, "game mesh"}};
    map_entries.insert(map_entries.end(), extra_map_entries.begin(), extra_map_entries.end());
    return index("Game",
                 {
                     mounted("DATA/FINAL/Champions/Briar.wad.client",
                             {{"skin0.bin", "game bin"}, {"linked.bin", "game bin"}, {MESH, "game mesh"}}),
                     mounted("DATA/FINAL/Maps/Shipping/Map11.wad.client", map_entries),
                 });
}

// Dropping the mesh would put the skin's textures on the default model.
auto shared_mesh_is_moved_and_the_bins_follow_it() -> void {
    auto const skin = bin({TEXTURE, MESH});
    auto const linked = bin({MESH});
    auto const mod = index("briar", {mounted("WAD/Briar.wad.client",
                                             {{"skin0.bin", skin}, {"linked.bin", linked}, {MESH, "mod mesh"}})});
    auto const overlay = wad::Index::overlay_from_mods(game_with_shared_mesh(), {mod});
    CHECK(read(overlay, "briar", MESH) == "game mesh");
    CHECK(read(overlay, "briar", MOVED) == "mod mesh");
    CHECK(read(overlay, "briar", "skin0.bin") == bin({TEXTURE, MOVED}));
    CHECK(read(overlay, "briar", "linked.bin") == bin({MOVED}));
    CHECK(overlay.mounts.size() == 1);
}

auto moved_entry_does_not_replace_an_existing_one() -> void {
    auto const skin = bin({MESH});
    auto const mod = index("briar", {mounted("WAD/Briar.wad.client", {{"skin0.bin", skin}, {MESH, "mod mesh"}})});
    auto const overlay = wad::Index::overlay_from_mods(game_with_shared_mesh({{MOVED, "game"}}), {mod});
    CHECK(read(overlay, "briar", MOVED) == "<missing>");
    CHECK(read(overlay, "briar", MOVED_NEXT) == "mod mesh");
    CHECK(read(overlay, "briar", "skin0.bin") == bin({MOVED_NEXT}));
}

auto shared_bin_keeps_the_game_data() -> void {
    auto const skin = bin({MESH});
    auto const mod = index("briar", {mounted("WAD/Briar.wad.client", {{"skin0.bin", skin}, {MESH, "mod mesh"}})});
    auto const overlay = wad::Index::overlay_from_mods(game_with_shared_mesh({{"skin0.bin", "game bin"}}), {mod});
    CHECK(read(overlay, "briar", "skin0.bin") == "game bin");
    CHECK(read(overlay, "briar", MESH) == "game mesh");
    CHECK(read(overlay, "briar", MOVED) == "<missing>");
}

} // namespace

int main() {
    map_wad_from_a_mod_survives_later_mods();
    mod_order_does_not_change_which_wads_are_written();
    champion_mod_does_not_pull_in_map_wads();
    entry_shared_with_another_wad_keeps_the_game_data();
    shared_mesh_is_moved_and_the_bins_follow_it();
    moved_entry_does_not_replace_an_existing_one();
    shared_bin_keeps_the_game_data();
    if (failures) return 1;
    std::puts("overlay: all tests passed");
}
