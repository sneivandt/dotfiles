local mod = "SUPER"
local resizeOnBorder = require("conf.resize-on-border")

-- Launch
hl.bind(mod .. " + Return", hl.dsp.exec_cmd("alacritty"))
hl.bind(mod .. " + e", hl.dsp.exec_cmd('thunar "$HOME"'))
hl.bind(mod .. " + c", hl.dsp.exec_cmd("chatgpt"))
hl.bind(mod .. " + p", hl.dsp.exec_cmd("fuzzel"))
hl.bind(mod .. " + o", hl.dsp.exec_cmd("~/.config/hypr/scripts/choose-browser.sh"))
hl.bind(mod .. " + g", hl.dsp.exec_cmd("~/.config/hypr/scripts/launch-github.sh"))
hl.bind(mod .. " + v", hl.dsp.exec_cmd("~/.config/hypr/scripts/choose-editor.sh"))

-- Standard media key symbols work regardless of their physical F-key positions.
-- Super + F1/F2/F3: mute/down/up; Super + F4: microphone mute;
-- Super + F5/F6: brightness down/up, including keyboards without media keys.
local function mediaBind(key, fallback, command, repeating)
    hl.bind(key, hl.dsp.exec_cmd(command), { locked = true, repeating = repeating })
    if fallback then
        hl.bind(mod .. " + " .. fallback, hl.dsp.exec_cmd(command), { repeating = repeating })
    end
end

mediaBind("XF86AudioMute", "F1", "~/.config/hypr/scripts/volume.sh mute", false)
mediaBind("XF86AudioLowerVolume", "F2", "~/.config/hypr/scripts/volume.sh down", true)
mediaBind("XF86AudioRaiseVolume", "F3", "~/.config/hypr/scripts/volume.sh up", true)
mediaBind("XF86AudioMicMute", "F4", "~/.config/hypr/scripts/volume.sh mic-mute", false)
mediaBind("XF86MonBrightnessDown", "F5", "~/.config/hypr/scripts/brightness.sh down", true)
mediaBind("XF86MonBrightnessUp", "F6", "~/.config/hypr/scripts/brightness.sh up", true)
mediaBind("XF86AudioPlay", nil, "~/.config/hypr/scripts/media.sh play-pause", false)
mediaBind("XF86AudioPause", nil, "~/.config/hypr/scripts/media.sh play-pause", false)
mediaBind("XF86AudioNext", nil, "~/.config/hypr/scripts/media.sh next", false)
mediaBind("XF86AudioPrev", nil, "~/.config/hypr/scripts/media.sh previous", false)

-- Window management
hl.bind(mod .. " + q", hl.dsp.window.close())
-- Fullscreen internally without notifying the client so browsers keep their tab bar.
hl.bind(mod .. " + f", hl.dsp.window.fullscreen_state({ internal = 2, client = 0, action = "toggle" }))
hl.bind(mod .. " + SHIFT + f", hl.dsp.window.fullscreen_state({ internal = 0, client = 2, action = "toggle" }))
hl.bind(mod .. " + j", hl.dsp.layout("cyclenext"))
hl.bind(mod .. " + k", hl.dsp.layout("cycleprev"))
hl.bind(mod .. " + SHIFT + j", hl.dsp.layout("swapnext"))
hl.bind(mod .. " + SHIFT + k", hl.dsp.layout("swapprev"))
hl.bind(mod .. " + h", hl.dsp.window.resize({ x = -20, y = 0, relative = true }))
hl.bind(mod .. " + l", hl.dsp.window.resize({ x = 20, y = 0, relative = true }))
hl.bind(mod .. " + t", function()
    hl.dispatch(hl.dsp.window.float({ action = "toggle" }))
    resizeOnBorder.update()
end)
hl.bind(mod .. " + comma", hl.dsp.layout("addmaster"))
hl.bind(mod .. " + period", hl.dsp.layout("removemaster"))

-- Lock screen
hl.bind(mod .. " + End", hl.dsp.exec_cmd("~/.config/hypr/scripts/lock-screen.sh"))

-- Screenshots
local capture = "~/.config/hypr/scripts/screenshot.sh "
hl.bind(mod .. " + SHIFT + s", hl.dsp.exec_cmd(capture .. "region"))
hl.bind(mod .. " + Print", hl.dsp.exec_cmd(capture .. "desktop"))
hl.bind("Print", hl.dsp.exec_cmd(capture .. "monitor"))

-- Workspaces
for i = 1, 9 do
    hl.bind(mod .. " + " .. i, hl.dsp.focus({ workspace = i }))
    hl.bind(mod .. " + SHIFT + " .. i, hl.dsp.window.move({ workspace = i, follow = false }))
end

-- Workspace cycling
hl.bind(mod .. " + Tab", hl.dsp.focus({ workspace = "e+1" }))
hl.bind(mod .. " + SHIFT + Tab", hl.dsp.focus({ workspace = "e-1" }))

-- Mouse bindings
hl.bind(mod .. " + mouse:272", hl.dsp.window.drag(), { mouse = true })
hl.bind(mod .. " + mouse:273", hl.dsp.window.resize(), { mouse = true })
