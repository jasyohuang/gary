import type { UpdateCheckDto } from "../types/gary";
import { DownloadIcon } from "./Icons";

export interface UpdatePillProps {
  updateInfo?: UpdateCheckDto | null;
  onOpenUpdate?: () => void;
}

/** Button that opens the update dialog. Renders nothing without an available update. */
export function UpdatePill({ updateInfo, onOpenUpdate }: UpdatePillProps) {
  if (!updateInfo?.update_available || !onOpenUpdate) return null;

  return (
    <button
      type="button"
      className="gary-update-pill"
      onClick={onOpenUpdate}
      title={`G.A.R.Y. v${updateInfo.latest_version} is available — click to update`}
      aria-label={`Update available: v${updateInfo.latest_version}. Open update dialog.`}
    >
      <DownloadIcon size={14} />
      <span>
        {updateInfo.auto_update_available
          ? `Update to v${updateInfo.latest_version}`
          : `v${updateInfo.latest_version} available`}
      </span>
    </button>
  );
}
