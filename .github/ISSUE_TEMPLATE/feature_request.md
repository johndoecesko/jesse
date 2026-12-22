name: Предложить улучшение
description: Идея новой функции или улучшения Jesse
title: "[Feature]: "
labels: ["enhancement"]
body:
  - type: textarea
    id: summary
    attributes:
      label: Суть предложения
      description: Опишите, какую задачу решает новая функция.
    validations:
      required: true
  - type: textarea
    id: details
    attributes:
      label: Детали реализации (опционально)
      description: Как вы видите это в интерфейсе или настройках?
