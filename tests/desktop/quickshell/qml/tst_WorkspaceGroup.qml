import QtQuick
import QtTest
import "../../../../symlinks/config/quickshell/bar" as Shell

Item {
    width: 800
    height: 60

    Component {
        id: groupComponent
        Shell.WorkspaceGroup {}
    }

    TestCase {
        name: "WorkspaceGroup"
        when: windowShown

        function workspace(id, monitor, occupied, active) {
            return {
                id: id,
                monitor: monitor,
                active: active,
                toplevels: {
                    values: occupied ? [
                        {}
                    ] : []
                }
            };
        }

        function makeGroup(workspaces, active, toplevel) {
            return createTemporaryObject(groupComponent, parent, {
                workspaces: workspaces,
                activeWorkspace: active,
                activeToplevel: toplevel,
                titleWidthBudget: 800
            });
        }

        function test_new_empty_workspace_does_not_temporarily_widen_group() {
            const monitor = {
                id: 0
            };
            const used = workspace(1, monitor, true, true);
            const empty = workspace(2, monitor, false, false);
            const title = {
                workspace: used,
                title: "Short title"
            };
            const group = makeGroup([used], used, title);
            const initialWidth = group.implicitWidth;

            group.workspaces = [used, empty];
            compare(group.shownWorkspaceIds, [1]);
            compare(group.implicitWidth, initialWidth);

            group.activeWorkspace = empty;
            compare(group.shownWorkspaceIds, [1, 2]);
            compare(group.titleText, "");
            compare(group.implicitWidth, 56);

            group.activeToplevel = null;
            compare(group.implicitWidth, 56);
            wait(200);
            compare(group.implicitWidth, 56);
        }

        function test_switch_between_empty_workspaces_never_adds_a_slot() {
            const monitor = {
                id: 0
            };
            const used = workspace(1, monitor, true, false);
            const oldEmpty = workspace(2, monitor, false, true);
            const newEmpty = workspace(3, monitor, false, false);
            const group = makeGroup([used, oldEmpty], oldEmpty, null);
            compare(group.implicitWidth, 56);

            group.workspaces = [used, oldEmpty, newEmpty];
            compare(group.implicitWidth, 56);
            group.activeWorkspace = newEmpty;
            compare(group.shownWorkspaceIds, [1, 3]);
            compare(group.implicitWidth, 56);
            group.workspaces = [used, newEmpty];
            compare(group.implicitWidth, 56);
            wait(200);
            compare(group.implicitWidth, 56);
        }

        function test_active_workspace_can_arrive_before_model_entry() {
            const monitor = {
                id: 0
            };
            const used = workspace(1, monitor, true, true);
            const empty = workspace(2, monitor, false, false);
            const group = makeGroup([used], used, {
                workspace: used,
                title: "Editor"
            });

            group.activeWorkspace = empty;
            compare(group.shownWorkspaceIds, [1, 2]);
            compare(group.implicitWidth, 56);
            group.workspaces = [used, empty];
            compare(group.implicitWidth, 56);
        }

        function test_other_monitors_active_empty_workspace_is_preserved() {
            const monitor = {
                id: 0
            };
            const used = workspace(1, monitor, true, true);
            const otherEmpty = workspace(4, {
                id: 1
            }, false, true);
            const retiring = workspace(2, monitor, false, true);
            const group = makeGroup([used, otherEmpty, retiring], used, null);
            compare(group.shownWorkspaceIds, [1, 4]);
        }

        function test_workspace_indicators_distinguish_active_other_monitor_urgent_and_occupied() {
            const monitor = { id: 0 };
            const current = workspace(1, monitor, true, true);
            const occupied = workspace(2, monitor, true, false);
            const otherMonitor = workspace(3, { id: 1 }, true, true);
            const urgent = {
                id: 4,
                monitor: monitor,
                active: false,
                urgent: true,
                toplevels: { values: [{}] }
            };
            const urgentToplevel = {
                id: 5,
                monitor: monitor,
                active: false,
                urgent: false,
                toplevels: { values: [{ urgent: true }] }
            };
            const group = makeGroup([current, occupied, otherMonitor, urgent, urgentToplevel], current, null);
            compare(group.shownWorkspaceIds, [1, 2, 3, 4, 5]);

            const activeDot = findChild(group, "workspaceIndicator1");
            const occupiedDot = findChild(group, "workspaceIndicator2");
            const otherDot = findChild(group, "workspaceIndicator3");
            const urgentDot = findChild(group, "workspaceIndicator4");
            const urgentToplevelDot = findChild(group, "workspaceIndicator5");

            tryCompare(activeDot, "width", 16);
            compare(activeDot.border.width, 0);
            tryCompare(occupiedDot, "width", 6);
            compare(occupiedDot.border.width, 0);
            tryCompare(otherDot, "width", 10);
            compare(otherDot.border.width, 1.5);
            compare(otherDot.color, Qt.color("transparent"));
            tryCompare(urgentDot, "width", 10);
            compare(urgentDot.color, Qt.color("#f7768e"));
            tryCompare(urgentToplevelDot, "width", 10);
            compare(urgentToplevelDot.color, Qt.color("#f7768e"));
        }

        function test_title_is_measured_without_waiting_for_layout() {
            const used = workspace(1, {
                id: 0
            }, true, true);
            const group = makeGroup([used], used, {
                workspace: used,
                title: "A"
            });
            verify(group.titleWidth > 20 && group.titleWidth < 40);
            compare(group.implicitWidth, 28 + group.titleWidth);

            group.activeToplevel = {
                workspace: used,
                title: "Long title ".repeat(20)
            };
            compare(group.titleWidth, 350);
            compare(group.implicitWidth, 378);

            group.titleWidthBudget = 100;
            compare(group.titleWidth, 100);
            group.titleWidthBudget = 79;
            compare(group.titleWidth, 0);
            compare(group.implicitWidth, 28);
        }

        function test_app_name_preserves_full_title_in_tooltip() {
            const used = workspace(1, {id: 0}, true, true);
            const window = {workspace: used, wayland: {appId: "code"}, title: "file.qml - project"};
            const group = makeGroup([used], used, window);
            compare(group.titleText, "Visual Studio Code");
            compare(findChild(group, "workspaceTitle").tooltip, window.title);
            group.activeToplevel = {workspace: used, lastIpcObject: {class: "unknown"}, title: "Other"};
            compare(group.titleText, "Other");
        }

        function test_narrow_strip_keeps_active_workspace_and_clicks_reachable() {
            const monitor = { id: 0 };
            const workspaces = [];
            for (let id = 1; id <= 9; id++)
                workspaces.push(workspace(id, monitor, true, id === 9));
            const group = makeGroup(workspaces, workspaces[8], null);
            group.maximumWorkspaceWidth = 96;
            const strip = findChild(group, "workspaceStrip");
            tryCompare(group, "workspaceWidth", 96);
            tryCompare(strip, "scrollPosition", 252 - strip.viewportWidth);
            const requested = [];
            group.workspaceRequested.connect(number => requested.push(number));
            mouseClick(strip, strip.width - 20 - 14, 14);
            compare(requested, [9]);

            group.activeWorkspace = workspaces[0];
            tryCompare(strip, "scrollPosition", 0);
            mouseClick(strip, 20 + 14, 14);
            compare(requested, [9, 1]);

            // A monitor resize must reveal its active workspace again.
            group.activeWorkspace = workspaces[8];
            group.maximumWorkspaceWidth = 68;
            tryCompare(strip, "scrollPosition", 252 - strip.viewportWidth);
            group.maximumWorkspaceWidth = 400;
            tryCompare(strip, "scrollPosition", 0);
            compare(group.workspaceWidth, 252);
        }

        function test_titles_that_fit_are_not_elided_data() {
            return [
                {
                    tag: "short",
                    title: "GitHub Copilot"
                },
                {
                    tag: "one-character",
                    title: "A"
                },
                {
                    tag: "near-width-limit",
                    title: "M"
                }
            ];
        }

        function test_titles_that_fit_are_not_elided(data) {
            const used = workspace(1, {
                id: 0
            }, true, true);
            const group = makeGroup([used], used, {
                workspace: used,
                title: data.title
            });
            const title = findChild(group, "workspaceTitle");
            verify(title !== null);
            if (data.tag === "near-width-limit") {
                // Size the fixture with the actual font, including CI's fallback fonts.
                const count = Math.floor((349 - 2 * title.horizontalPadding) / title.naturalTextWidth);
                group.activeToplevel = { workspace: used, title: data.title.repeat(count) };
                verify(group.titleWidth > 320);
            }
            verify(group.titleWidth < 350);
            verify(waitForRendering(group));
            tryCompare(title, "textTruncated", false);
        }
    }
}
