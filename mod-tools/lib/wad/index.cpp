#include <cctype>
#include <cstring>
#include <error.hpp>
#include <functional>
#include <io/file.hpp>
#include <optional>
#include <wad/index.hpp>

using namespace lol;
using namespace lol::wad;

namespace {

// Calls `func(offset, path)` for each `ASSETS/...` path in a property bin.
// Strings in a bin are not terminated, they follow their 16-bit length.
template <typename Func>
auto foreach_asset_path(std::string_view bin, Func&& func) -> void {
    static constexpr auto PREFIX = std::string_view{"assets/"};
    for (std::size_t pos = 2; pos + PREFIX.size() <= bin.size(); ++pos) {
        auto const matches = std::equal(PREFIX.begin(), PREFIX.end(), bin.begin() + pos, [](char lhs, char rhs) {
            return lhs == static_cast<char>(std::tolower(static_cast<unsigned char>(rhs)));
        });
        if (!matches) continue;
        auto const size = static_cast<std::size_t>(static_cast<unsigned char>(bin[pos - 2])) |
                          static_cast<std::size_t>(static_cast<unsigned char>(bin[pos - 1])) << 8;
        if (size < PREFIX.size() || size > bin.size() - pos) continue;
        func(pos, bin.substr(pos, size));
    }
}

// A path of the same length that `taken` does not know, made by numbering the
// end of the file name: `Briar_Base.skn` becomes `Briar_Bas0.skn`.
auto unused_path(std::string_view path, std::function<bool(hash::Xxh64)> const& taken) -> std::optional<std::string> {
    auto const name = path.rfind('/') + 1;
    auto const dot = path.rfind('.');
    auto const end = dot == std::string_view::npos || dot < name ? path.size() : dot;
    for (std::size_t digits = 1, limit = 10; digits <= 3 && digits <= end - name; ++digits, limit *= 10) {
        for (std::size_t number = 0; number < limit; ++number) {
            auto result = std::string{path};
            auto rest = number;
            for (auto i = end; i != end - digits; rest /= 10) result[--i] = static_cast<char>('0' + rest % 10);
            if (!taken(hash::Xxh64::from_path(std::string_view{result}))) return result;
        }
    }
    return std::nullopt;
}

// Give the mod's version of each `shared` entry a path of its own, and point
// the mod's bins at it. Entries that no bin names stay where they are.
auto move_shared_entries(Archive& archive,
                         Archive::Map const& shared,
                         std::function<bool(hash::Xxh64)> const& in_use) -> void {
    auto const taken = [&](hash::Xxh64 name) { return archive.entries.contains(name) || in_use(name); };
    auto moved = std::map<hash::Xxh64, std::string>{};
    auto bins = Archive::Map{};
    for (auto const& [name, data] : archive.entries) {
        if (data.extension() == ".bin") bins.emplace(name, data);
    }
    for (auto const& [name, data] : bins) {
        auto const raw = data.into_decompressed();
        auto const bin = std::string_view{raw.bytes_data(), raw.bytes_size()};
        auto patched = std::vector<char>{};
        foreach_asset_path(bin, [&](std::size_t pos, std::string_view path) {
            auto const old_name = hash::Xxh64::from_path(path);
            auto const entry = shared.find(old_name);
            if (entry == shared.end()) return;
            auto target = moved.find(old_name);
            if (target == moved.end()) {
                auto new_path = unused_path(path, taken);
                if (!new_path) return;
                logi("Moved shared entry {} to {}", std::string{path}, *new_path);
                archive.entries.insert_or_assign(hash::Xxh64::from_path(std::string_view{*new_path}), entry->second);
                target = moved.emplace(old_name, std::move(*new_path)).first;
            }
            if (patched.empty()) patched.assign(bin.begin(), bin.end());
            std::memcpy(patched.data() + pos, target->second.data(), target->second.size());
        });
        if (patched.empty()) continue;
        archive.entries.insert_or_assign(name, EntryData::from_raw(io::Bytes::from_vector(std::move(patched)), 0));
    }
    for (auto const& [name, data] : shared) {
        if (moved.contains(name)) continue;
        logi("Skipping shared entry {:#016x} (present in another game wad)", name);
    }
}

} // namespace

auto Index::from_game_folder(fs::path const& game_path) -> Index {
    lol_trace_func(lol_trace_var("{}", game_path));
    auto index = Index{game_path.filename().generic_string()};
    if (fs::path final_path = game_path / "DATA" / "FINAL"; fs::exists(final_path)) {
        index.add_from_game_folder(final_path, game_path);
    }
    return index;
}

auto Index::add_from_game_folder(fs::path const& path, fs::path const& game_path) -> void {
    for (auto const& dirent : fs::directory_iterator(path)) {
        auto path = dirent.path();
        auto filename = path.filename().generic_string();
        if (dirent.is_directory()) {
            if (filename.ends_with(".wad") || filename.ends_with(".wad.client")) {
                continue;
            }
            this->add_from_game_folder(path, game_path);
        } else {
            if (!filename.ends_with(".wad.client")) {
                continue;
            }
            auto mounted = Mounted{};
            if (auto error = mounted.read_from_game_file(path, game_path)) {
                logw("Failed to open game wad file {}: {}", path, error);
                continue;
            }
            auto name = mounted.name();
            mounts.insert_or_assign(std::move(name), std::move(mounted));
        }
    }
}

auto Index::from_mod_folder(fs::path const& mod_path) -> Index {
    lol_trace_func(lol_trace_var("{}", mod_path));
    lol_throw_if_msg(!fs::exists(mod_path / "META" / "info.json"), "Not valid mod!");
    auto index = Index{mod_path.filename().generic_string()};
    if (fs::path wads_path = mod_path / "WAD"; fs::exists(wads_path)) {
        for (auto const& dirent : fs::directory_iterator(wads_path)) {
            auto path = dirent.path();
            auto mounted = Mounted{};
            if (dirent.is_regular_file()) {
                if (auto error = mounted.read_from_mod_file(path, mod_path)) {
                    logw("Failed to open mod wad file {}: {}", path, error);
                    continue;
                }
            } else if (dirent.is_directory()) {
                if (auto error = mounted.read_from_mod_folder(path, mod_path)) {
                    logw("Failed to open mod wad folder {}: {}", path, error);
                    continue;
                }
            } else {
                continue;
            }
            auto name = mounted.name();
            index.mounts.insert_or_assign(std::move(name), std::move(mounted));
        }
    }
    if (fs::path raw_path = mod_path / "RAW"; fs::exists(raw_path)) {
        auto mounted = Mounted{};
        mounted.relpath = "WAD/_RAW.wad.client";
        mounted.archive = Archive::pack_from_directory(raw_path);
        auto name = mounted.name();
        index.mounts.insert_or_assign(std::move(name), std::move(mounted));
    }
    return index;
}

auto Index::write_to_directory(fs::path const& dir) const -> void {
    lol_trace_func(lol_trace_var("{}", this->name), lol_trace_var("{}", dir));
    fs::create_directories(dir);
    for (auto const& [mount_name, mounted] : mounts) {
        logi("Writing wad: {}", mounted.relpath);
        auto const& [relpath, archive] = mounted;
        archive.write_to_file(dir / relpath);
    }
}

auto Index::cleanup_in_directory(fs::path const& dir) const -> void {
    lol_trace_func(lol_trace_var("{}", this->name), lol_trace_var("{}", dir));
    for (auto const& dirent : fs::recursive_directory_iterator(dir)) {
        auto path = dirent.path();
        auto filename = path.filename().generic_string();
        auto wadclient = std::string_view{".wad.client"};
        if (!filename.ends_with(".wad.client")) {
            continue;
        }
        if (dirent.is_regular_file() && !mounts.contains(Mounted::make_name(path.filename()))) {
            fs::remove(path);
        }
    }
}

auto Index::find_by_overlap(Archive const& archive) const noexcept -> Mounted const* {
    std::size_t max_count = 0;
    Mounted const* found = nullptr;
    for (auto const& [mount_name, mounted] : mounts) {
        auto count = std::size_t{};
        mounted.archive.foreach_overlap(
            archive,
            [&](Archive::Map::const_reference lhs, Archive::Map::const_reference rhs) { ++count; });
        if (count > max_count) {
            max_count = count;
            found = &mounted;
        }
    }
    return found;
}

auto Index::find_by_mount_name(std::string const& mount_name) const noexcept -> Mounted const* {
    if (auto base = mounts.find(mount_name); base != mounts.end()) {
        return &base->second;
    }
    return nullptr;
}

auto Index::find_by_mount_name_or_overlap(std::string const& mount_name, Archive const& archive) const noexcept
    -> Mounted const* {
    if (auto base = find_by_mount_name(mount_name)) {
        return base;
    }
    return find_by_overlap(archive);
}

auto Index::touch() -> void {
    for (auto& [mount_name, mounted] : mounts) {
        mounted.archive.touch();
    }
}

auto Index::rebase_from_game(Index const& game) const -> Index {
    lol_trace_func(lol_trace_var("{}", this->name));
    auto copy = Index{};
    for (auto const& [mount_name, mounted] : mounts) {
        if (mount_name.empty() || !game.mounts.contains(mount_name)) {
            auto base_mounted = game.find_by_overlap(mounted.archive);
            lol_throw_if_msg(!base_mounted, "Failed to find base wad for: {}", mount_name);
            auto fixed = Mounted{mounted.relpath.parent_path() / base_mounted->relpath.filename(), mounted.archive};
            copy.mounts.emplace(base_mounted->name(), std::move(fixed));
            continue;
        }
        copy.mounts.emplace(mount_name, mounted);
    }
    return copy;
}

auto Index::overlay_from_mods(Index const& game, std::vector<Index> const& mods) -> Index {
    auto overlay = Index{};
    for (auto const& mod : mods) {
        overlay.add_overlay_mod(game, mod);
    }
    return overlay;
}

auto Index::add_overlay_mod(Index const& game, Index const& mod) -> void {
    lol_trace_func(lol_trace_var("{}", mod.name));
    for (auto const& mod_mounted : mod.mounts) {
        auto const& mod_mount_name = mod_mounted.first;
        auto const& mod_mounted_archive = mod_mounted.second.archive;
        auto base_mounted = game.find_by_mount_name_or_overlap(mod_mount_name, mod_mounted_archive);
        lol_throw_if_msg(!base_mounted, "Failed to find base wad for: {}", mod_mount_name);
        auto combined_mounted = mounts.find(mod_mount_name);
        if (combined_mounted == mounts.end()) {
            combined_mounted = mounts.emplace_hint(combined_mounted, base_mounted->name(), *base_mounted);
        }

        // The game refuses to mount two WADs that share an entry name with
        // different checksums ("WadFile mount failed / Inconsistent"). Changing
        // a shared entry would mean rewriting every WAD that has it, including
        // the multi-GB map WADs, so shared entries keep the game's data. Maps
        // carry the default model of many champions, which is the path skins
        // ship their own model under, so the mod's version has to live on under
        // another name: dropping it puts the skin's textures on that model.
        auto const in_another_wad = [&](hash::Xxh64 name) {
            for (auto const& [extra_mount_name, extra_mounted] : game.mounts) {
                if (&extra_mounted != base_mounted && extra_mounted.archive.entries.contains(name)) return true;
            }
            return false;
        };
        auto filtered_archive = mod_mounted_archive;
        auto shared = Archive::Map{};
        for (auto it = filtered_archive.entries.begin(); it != filtered_archive.entries.end();) {
            if (in_another_wad(it->first)) {
                shared.insert(*it);
                it = filtered_archive.entries.erase(it);
            } else {
                ++it;
            }
        }
        if (!shared.empty()) {
            auto const& overlay_entries = combined_mounted->second.archive.entries;
            move_shared_entries(filtered_archive, shared, [&](hash::Xxh64 name) {
                return overlay_entries.contains(name) || in_another_wad(name);
            });
        }

        combined_mounted->second.archive.merge_in(filtered_archive);
    }
}

auto Index::resolve_conflicts(Index const& other, bool ignore) -> void {
    lol_trace_func(lol_trace_var("{}", this->name), lol_trace_var("{}", other.name));
    for (auto& [mount_name, mounted] : mounts) {
        for (auto const& [other_mount_name, other_mounted] : other.mounts) {
            mounted.resolve_conflicts(other_mounted, ignore);
        }
    }
}
