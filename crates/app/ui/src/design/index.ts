// The design system: the B6 component vocabulary and the helpers it shares.
// Adding a component needs a gallery entry and a reason the existing ones cannot do it.
export { ActionButton } from "./components/ActionButton";
export { Checkbox } from "./components/Checkbox";
export { AppShell, BigmanMark, type ShellTab } from "./components/AppShell";
export { ConfirmDanger } from "./components/ConfirmDanger";
export { CoverageList, SKIP_REASON } from "./components/CoverageList";
export { DataTable } from "./components/DataTable";
export { DiffView, type DiffHunk, type DiffLine } from "./components/DiffView";
export { Drilldown } from "./components/Drilldown";
export { Disclosure } from "./components/Disclosure";
export { EmptyState } from "./components/EmptyState";
export { EvidenceBlock } from "./components/EvidenceBlock";
export { FilterChips } from "./components/FilterChips";
export { FileTree, type FileTreeEntry, type FileTreeGroup } from "./components/FileTree";
export { FirstSeenMarker } from "./components/FirstSeenMarker";
export { IncompleteNotice } from "./components/IncompleteNotice";
export { KeyValue, type KeyValueItem } from "./components/KeyValue";
export { PageHeader } from "./components/PageHeader";
export { PathPicker } from "./components/PathPicker";
export { PathText } from "./components/PathText";
export { PreviewDialog } from "./components/PreviewDialog";
export { ProgressRow } from "./components/ProgressRow";
export { SearchField } from "./components/SearchField";
export { SegmentedTabs } from "./components/SegmentedTabs";
export { Select } from "./components/Select";
export { maxSeverity, SEVERITY_RANK, SeverityBadge } from "./components/SeverityBadge";
export { ShareKey, ShareList, type ShareRow } from "./components/ShareList";
export { Skeleton } from "./components/Skeleton";
export { Sparkline } from "./components/Sparkline";
export { seriesColor, StackedAreaChart, unrecorded, type AreaLayer } from "./components/StackedAreaChart";
export { StatusLine } from "./components/StatusLine";
export { StatusTile, type TileState } from "./components/StatusTile";
export { Tally } from "./components/Tally";
export { TextField } from "./components/TextField";
export { ThroughputChart, type ThroughputSeries } from "./components/ThroughputChart";
export { Timeline } from "./components/Timeline";
export { Toast, Toaster, useToasts, type ToastAction } from "./components/Toast";
export { Toggle } from "./components/Toggle";
export { useDrilldown, type Panel } from "./drilldown";
export { useNavigate, type Navigate } from "./navigate";
export * from "./format";
export { fold, layout, type Occurrence, type Pinned, type TimelineEntry } from "./timeline";
export { applyTheme, storedTheme, type ThemeChoice } from "./theme";
export {
  AboutRule,
  FindingEvidence,
  baseName,
  reportFigure,
  reportName,
  reportOccurrence,
  reportOccurrences,
  ReportPanel,
  reportSeverity,
  reportStatus,
  reportTitle,
  verifiesDetection,
  type ReportResult,
} from "./report";
export { ActionDialog, ActionDialogHost, closeActionDialog, openActionDialog } from "./action";
export { AutomaticChecks, LOCKED_NOTE, SWITCHES } from "./automatic";
export { CheckStatus } from "./check";
export { DaemonGate } from "./daemon-gate";
export { ReportById } from "./report-by-id";
export { EventPanel, eventOccurrence, sourceLabel } from "./events";
export {
  ClosedBar,
  countByPlace,
  DecisionFor,
  detailKey,
  itemContext,
  itemSentence,
  MarkReviewed,
  PanelFooter,
  PLACE_LABEL,
  placeOf,
  provideDecision,
  ReviewBar,
  sameItem,
  useOpenItemFor,
  VERB_LABEL,
  type DecisionPlace,
  type OnDecide,
} from "./attention";
export { ReceiptById, ReceiptPanel, receiptResult } from "./receipt";
export { SendingNote } from "./sending";
export { useRoomBelow } from "./room";
export { TransactionPreviewHost, usePreviews, WaitingIndicator } from "./transaction-preview";
export { FlaggedFiles, heldIn } from "./report-actions";
export { hardeningSummary, type HardeningSummary } from "./hardening";
export { LastResult } from "./last-result";
export { NotificationControl, notificationLevel, type NotificationLevel } from "./notifications";
export { SourceGapLine, SourceRemedy } from "./source-gap";
export {
  readinessItems,
  readinessLeft,
  ReadyDetail,
  ScheduleLine,
  scheduledCheck,
  useLatestStartup,
  type ReadyId,
  type ReadyItem,
  type ReadyNavigation,
} from "./readiness";
