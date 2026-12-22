---
name: windows-gui-automation-qa
description: "Inspects and tests complete Windows desktop applications using planned, consolidated GUI automation rather than fragmented per-tab scripts."
---

# Windows GUI Automation and Full-Application QA

## Mission
Test the application as a complete user-facing system. Inspect the actual application window, plan the full campaign, and execute related workflows through one orchestrated test runner.

## Inspection
- Prefer application-window capture or UI Automation element inspection over screenshots of the entire desktop.
- Identify the main window, navigation, tabs, dialogs, menus, forms, tables, status areas, and key actions.
- Inspect control names, automation IDs, roles, enabled states, and visible labels where possible.
- Use screenshots only when needed for visual layout or controls inaccessible to UI Automation.
- Do not assume tabs or workflows from a partial screenshot.

## Planning
Create a test matrix covering every relevant section, primary workflows, cross-section workflows, validation, permissions, persistence, error states, and recovery. Include setup, test data, expected outcomes, cleanup, and evidence capture.

## Automation stack
- Primary: pywinauto / Windows UI Automation for semantic controls.
- Fallback: PyAutoGUI for controls that cannot be accessed semantically.
- Pillow for image cropping and visual evidence.
- pytest for assertions, fixtures, and reports.
- PowerShell for process launch/termination and environment setup, not blind coordinate-based navigation.

## Runner architecture
Use one orchestrated entry point for the campaign. The code may be modular (page objects, helpers, fixtures, test modules), but all relevant tests must be launched through a single runner or command. Do not create one unrelated manually executed script per tab.

Suggested layout:
```text
tests/gui/
  conftest.py
  pages/
  test_application_workflows.py
  run_full_suite.py
artifacts/
  screenshots/
  logs/
  reports/
```

## Reliability
Wait for observable conditions, not arbitrary long sleeps. Verify focus and window identity before typing. Use stable selectors before coordinates. Capture a focused application screenshot on failure. Avoid clicking destructive controls unless the test environment and cleanup strategy are confirmed.

## Reporting
Report tested workflows, passed/failed/blocked cases, evidence paths, environment, and known limitations. A click is not proof of success; assert the resulting state or persisted data.
