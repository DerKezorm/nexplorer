// Ein Knopf, den auch die Eingabetaste betätigt, wenn er den Fokus hat (von Haus aus täte es nur die Leertaste)

import QtQuick
import QtQuick.Controls as QQC2

QQC2.Button {
    id: knopf
    Keys.onReturnPressed: e => { if (!e.isAutoRepeat && knopf.enabled) knopf.clicked() }
    Keys.onEnterPressed: e => { if (!e.isAutoRepeat && knopf.enabled) knopf.clicked() }
}
