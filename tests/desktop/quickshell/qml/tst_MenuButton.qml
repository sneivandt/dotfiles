import QtQuick
import QtTest
import "../../../../symlinks/config/quickshell/components" as Components
import "../../../../symlinks/config/quickshell/lib/Theme.js" as Theme

Item {
    width: 320
    height: 180

    Component {
        id: buttonComponent

        Components.MenuButton {
            width: 260
            label: "A choice"
        }
    }

    TestCase {
        name: "MenuButton"
        when: windowShown

        function test_selected_rows_show_a_trailing_checkmark() {
            const button = createTemporaryObject(buttonComponent, parent);
            verify(button !== null);
            const indicator = findChild(button, "menuSelectionIndicator");
            verify(indicator !== null);
            compare(indicator.visible, false);

            button.selected = true;
            compare(indicator.visible, true);
            compare(indicator.text, "\uf00c");
            compare(indicator.color, Qt.color(Theme.blue));
            compare(button.background.border.width, 0);
            tryCompare(button.background, "color", Qt.color(Theme.blueSoft));

            button.showSelectionIndicator = false;
            compare(indicator.visible, false);
            button.showSelectionIndicator = true;
            button.selected = false;
            compare(indicator.visible, false);
        }

        function test_tab_outline_is_distinct_from_keyboard_focus() {
            const button = createTemporaryObject(buttonComponent, parent, { tab: true, centerLabel: true });
            verify(button !== null);
            const indicator = findChild(button, "menuSelectionIndicator");
            verify(indicator !== null);
            compare(button.implicitHeight, 40);
            compare(button.background.radius, Theme.controlRadius);
            compare(button.background.border.width, 0);

            button.selected = true;
            compare(indicator.visible, false);
            compare(button.background.border.width, 1);
            compare(button.background.border.color, Qt.color(Theme.blue));
            tryCompare(button.background, "color", Qt.color(Theme.selected));

            button.forceActiveFocus(Qt.TabFocusReason);
            tryCompare(button, "visualFocus", true);
            compare(button.background.border.width, 1);
            compare(button.background.border.color, Qt.color(Theme.foreground));

            button.selected = false;
            compare(indicator.visible, false);
            compare(button.background.border.color, Qt.color(Theme.blue));
            button.focus = false;
            tryCompare(button, "visualFocus", false);
            compare(button.background.border.width, 0);
        }
    }
}
