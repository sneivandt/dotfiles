import QtQuick
import QtTest
import Quickshell
import "../../../../symlinks/config/quickshell/components" as Components

Item {
    width: 480
    height: 600

    Component {
        id: popupComponent

        Components.ShellPopup {
            anchorItem: null
            panelWidth: 320

            Rectangle {
                width: parent.width
                height: 120
            }
        }
    }

    TestCase {
        name: "ShellPopup"
        when: windowShown

        function initTestCase() {
            verify(Quickshell.testMode === true, "Run with -import tests/qml/mocks; live Quickshell services are forbidden.");
        }

        function test_open_and_escape_dismissal() {
            const popup = createTemporaryObject(popupComponent, parent);
            verify(popup !== null);
            compare(popup.visible, false);

            popup.visible = true;
            tryCompare(popup, "reveal", 1);
            compare(popup.closing, false);

            keyClick(Qt.Key_Escape);
            tryCompare(popup, "visible", false);
            compare(popup.reveal, 0);
        }

        function test_escape_emits_signal_when_dismiss_on_escape_is_false() {
            const popup = createTemporaryObject(popupComponent, parent, {
                dismissOnEscape: false
            });
            verify(popup !== null);
            let escaped = 0;
            popup.escapePressed.connect(() => escaped++);

            popup.visible = true;
            tryCompare(popup, "reveal", 1);

            keyClick(Qt.Key_Escape);
            compare(escaped, 1);
            compare(popup.visible, true);
            compare(popup.closing, false);

            popup.close();
            tryCompare(popup, "visible", false);
        }

        function test_spinners_do_not_animate_in_hidden_windows() {
            const win = createTemporaryObject(hiddenSpinnerWindowComponent, parent);
            verify(win !== null);
            compare(win.visible, false);
            const banner = findChild(win, "hiddenBanner");
            const iconButton = findChild(win, "hiddenIconButton");
            verify(banner !== null && iconButton !== null);
            verify(banner.visible && iconButton.visible);

            wait(80);
            compare(iconButton.contentItem.rotation, 0);
            for (const child of banner.children) {
                for (const grandchild of child.children) {
                    if (grandchild instanceof Text && grandchild.rotation !== undefined)
                        compare(grandchild.rotation, 0);
                }
            }

            const visibleButton = createTemporaryObject(visibleIconButtonComponent, parent);
            verify(visibleButton !== null);
            tryVerify(() => visibleButton.contentItem.rotation > 0);
        }

        function test_destroying_popup_same_frame_after_open_does_not_throw() {
            const popup = popupComponent.createObject(parent);
            verify(popup !== null);
            popup.visible = true;
            popup.destroy();
            wait(20);
        }
    }

    Component {
        id: hiddenSpinnerWindowComponent

        Window {
            visible: false
            width: 240
            height: 160

            Components.MenuBanner {
                objectName: "hiddenBanner"
                visible: true
                spinning: true
                text: "Loading..."
            }

            Components.MenuIconButton {
                objectName: "hiddenIconButton"
                visible: true
                spinning: true
                glyph: "X"
            }
        }
    }

    Component {
        id: visibleIconButtonComponent

        Components.MenuIconButton {
            visible: true
            spinning: true
            glyph: "X"
        }
    }
}
