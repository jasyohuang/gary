import { useEffect, useRef, useState, type ReactNode } from "react";
import type { PetDto } from "../types/gary";
import {
  AlertIcon,
  BookOpenIcon,
  CloseIcon,
  HeartIcon,
  LeafIcon,
  MoonIcon,
  RefreshIcon,
  SparklesIcon,
  TerminalIcon,
} from "./Icons";

export interface GaryPetProps {
  pet: PetDto;
  activeWorkersCount?: number;
  liveWorkersCount?: number;
  inReviewCount?: number;
  onFeed: () => void | Promise<PetDto | void>;
  onPat: () => void | Promise<PetDto | void>;
  onCycleHat: () => void | Promise<PetDto | void>;
}

type GaryMoodKey = "hungry" | "celebrating" | "working" | "review" | "chill" | "sleepy";

interface MoodInfo {
  key: GaryMoodKey;
  label: string;
  icon: ReactNode;
}

function deriveMood(
  pet: PetDto,
  activeWorkersCount: number,
  liveWorkersCount: number | undefined,
  inReviewCount: number,
  justCelebrated: boolean,
): MoodInfo {
  if (pet.hunger < 35) {
    return {
      key: "hungry",
      label: "Hungry — toss Gary a crisp leaf!",
      icon: <AlertIcon size={14} />,
    };
  }
  if (justCelebrated || (pet.happiness >= 95 && pet.tasks_celebrated > 0)) {
    return {
      key: "celebrating",
      label: `Celebrating ${pet.tasks_celebrated} shipped task${pet.tasks_celebrated === 1 ? "" : "s"}!`,
      icon: <SparklesIcon size={14} />,
    };
  }
  if (activeWorkersCount > 0) {
    const label =
      liveWorkersCount !== undefined
        ? `Supervising ${liveWorkersCount} live · ${activeWorkersCount} busy`
        : `Supervising ${activeWorkersCount} busy worker${activeWorkersCount === 1 ? "" : "s"}`;
    return {
      key: "working",
      label,
      icon: <TerminalIcon size={14} />,
    };
  }
  if (inReviewCount > 0) {
    return {
      key: "review",
      label: `${inReviewCount} task${inReviewCount === 1 ? "" : "s"} waiting at the Gate`,
      icon: <BookOpenIcon size={14} />,
    };
  }
  if ((liveWorkersCount ?? 0) > 0) {
    return {
      key: "chill",
      label: `Supervising ${liveWorkersCount} live · 0 busy`,
      icon: <LeafIcon size={14} />,
    };
  }
  if (pet.happiness >= 70) {
    return {
      key: "chill",
      label: "Cozy in the terrarium",
      icon: <LeafIcon size={14} />,
    };
  }
  return {
    key: "sleepy",
    label: "Resting quietly",
    icon: <MoonIcon size={14} />,
  };
}

export function GaryPet({
  pet,
  activeWorkersCount = 0,
  liveWorkersCount,
  inReviewCount = 0,
  onFeed,
  onPat,
  onCycleHat,
}: GaryPetProps) {
  const [busyAction, setBusyAction] = useState<"feed" | "pat" | "hat" | null>(
    null,
  );
  const [reaction, setReaction] = useState<string | null>(null);
  const [justCelebrated, setJustCelebrated] = useState(false);
  const prevCelebratedRef = useRef(pet.tasks_celebrated);
  const reactionTimerRef = useRef<number | null>(null);

  useEffect(() => {
    if (pet.tasks_celebrated > prevCelebratedRef.current) {
      setJustCelebrated(true);
      setReaction("Task shipped! +XP");
      const timer = window.setTimeout(() => {
        setJustCelebrated(false);
        setReaction(null);
      }, 3200);
      prevCelebratedRef.current = pet.tasks_celebrated;
      return () => window.clearTimeout(timer);
    }
    prevCelebratedRef.current = pet.tasks_celebrated;
    return undefined;
  }, [pet.tasks_celebrated]);

  useEffect(() => {
    return () => {
      if (reactionTimerRef.current !== null) {
        window.clearTimeout(reactionTimerRef.current);
      }
    };
  }, []);

  const showReaction = (msg: string) => {
    setReaction(msg);
    if (reactionTimerRef.current !== null) {
      window.clearTimeout(reactionTimerRef.current);
    }
    reactionTimerRef.current = window.setTimeout(() => {
      setReaction(null);
    }, 1800);
  };

  async function runAction(
    action: "feed" | "pat" | "hat",
    fn: () => void | Promise<PetDto | void>,
    label: string,
  ) {
    if (busyAction) return;
    try {
      setBusyAction(action);
      const result = await fn();
      if (result && result.level > pet.level) {
        showReaction(`Level ${result.level} unlocked!`);
      } else {
        showReaction(label);
      }
    } finally {
      setBusyAction(null);
    }
  }

  const mood = deriveMood(
    pet,
    activeWorkersCount,
    liveWorkersCount,
    inReviewCount,
    justCelebrated,
  );
  const xpMax = Math.max(1, pet.xp_for_next_level);
  const xpPct = Math.min(100, Math.round((pet.xp / xpMax) * 100));
  const happinessPct = Math.min(100, Math.max(0, pet.happiness));
  const hungerPct = Math.min(100, Math.max(0, pet.hunger));

  return (
    <section className="gary-pet-card" aria-labelledby="gary-pet-heading">
      <div className="gary-pet-header">
        <div className="gary-pet-title-row">
          <h3 id="gary-pet-heading" className="gary-pet-name">
            {pet.name}
          </h3>
          <span className="gary-pet-level-badge">Lv. {pet.level}</span>
          <span
            className="gary-pet-hat-badge"
            title={`Equipped hat (${pet.unlocked_hat_count}/6 unlocked)`}
          >
            <span
              aria-hidden="true"
              style={{ display: "inline-flex", alignItems: "center" }}
            >
              {pet.hat_emoji || <CloseIcon size={12} />}
            </span>
            <span>{pet.hat_id}</span>
          </span>
        </div>

        <div className={`gary-pet-mood gary-pet-mood--${mood.key}`}>
          <span
            aria-hidden="true"
            style={{ display: "inline-flex", alignItems: "center" }}
          >
            {mood.icon}
          </span>
          <span>{mood.label}</span>
        </div>
      </div>

      <div className={`gary-pet-terrarium gary-pet-terrarium--${mood.key}`}>
        {reaction ? (
          <div className="gary-pet-reaction" role="status" aria-live="polite">
            {reaction}
          </div>
        ) : null}

        <button
          type="button"
          className={`gary-pet-snail-stage gary-pet-snail--mood-${mood.key}`}
          aria-label={`Pat ${pet.name} the snail`}
          disabled={busyAction !== null}
          onClick={() => void runAction("pat", onPat, "+5 XP · Shell patted")}
        >
          <svg
            className="gary-pet-svg"
            viewBox="0 0 220 130"
            width="220"
            height="130"
            role="img"
            aria-label={`${pet.name} the snail wearing ${pet.hat_id} hat`}
          >
            <defs>
              <linearGradient id="garyTerrariumSoil" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="#2b5948" />
                <stop offset="100%" stopColor="#1b352c" />
              </linearGradient>
              <linearGradient id="garyShellGrad" x1="0" y1="0" x2="1" y2="1">
                <stop offset="0%" stopColor="#f59e0b" />
                <stop offset="100%" stopColor="#d97706" />
              </linearGradient>
              <linearGradient id="garyBodyGrad" x1="0" y1="0" x2="1" y2="0">
                <stop offset="0%" stopColor="#5eead4" />
                <stop offset="100%" stopColor="#2dd4bf" />
              </linearGradient>
            </defs>

            {/* Mossy terrarium floor & foliage */}
            <path
              d="M 10 108 Q 65 96 115 104 T 210 106 L 210 124 L 10 124 Z"
              fill="url(#garyTerrariumSoil)"
            />
            <ellipse cx="36" cy="108" rx="14" ry="5" fill="#34d399" opacity="0.35" />
            <ellipse cx="182" cy="107" rx="18" ry="6" fill="#34d399" opacity="0.3" />
            <path
              d="M 24 106 Q 18 88 28 80 Q 34 92 28 106 Z"
              fill="#10b981"
              opacity="0.7"
            />
            <path
              d="M 192 106 Q 198 84 185 78 Q 180 92 188 106 Z"
              fill="#10b981"
              opacity="0.65"
            />

            {/* Snail body */}
            <path
              className="gary-snail-body"
              d="M 48 104 Q 42 92 56 88 L 136 86 Q 152 84 162 72 Q 172 64 178 76 Q 183 88 174 99 Q 165 107 142 107 L 60 107 Q 50 107 48 104 Z"
              fill="url(#garyBodyGrad)"
            />

            {/* Eye stalks */}
            <line
              x1="164"
              y1="74"
              x2="160"
              y2="52"
              stroke="#2dd4bf"
              strokeWidth="4.5"
              strokeLinecap="round"
            />
            <line
              x1="174"
              y1="76"
              x2="178"
              y2="54"
              stroke="#2dd4bf"
              strokeWidth="4.5"
              strokeLinecap="round"
            />

            {/* Eyes */}
            <circle cx="160" cy="49" r="6" fill="#ffffff" />
            <circle cx="178" cy="51" r="6" fill="#ffffff" />
            {mood.key === "sleepy" ? (
              <>
                <line x1="156" y1="49" x2="164" y2="49" stroke="#0f172a" strokeWidth="2" strokeLinecap="round" />
                <line x1="174" y1="51" x2="182" y2="51" stroke="#0f172a" strokeWidth="2" strokeLinecap="round" />
              </>
            ) : (
              <>
                <circle cx="161" cy="49" r="2.8" fill="#0f172a" />
                <circle cx="179" cy="51" r="2.8" fill="#0f172a" />
                <circle cx="162" cy="48" r="1" fill="#ffffff" />
                <circle cx="180" cy="50" r="1" fill="#ffffff" />
              </>
            )}

            {/* Mouth expression */}
            {mood.key === "hungry" ? (
              <ellipse cx="170" cy="88" rx="3.2" ry="4" fill="#0f172a" />
            ) : (
              <path
                d="M 164 87 Q 170 93 176 87"
                fill="none"
                stroke="#0f172a"
                strokeWidth="2.2"
                strokeLinecap="round"
              />
            )}

            {/* Snail shell */}
            <g className="gary-snail-shell">
              <circle cx="100" cy="70" r="34" fill="url(#garyShellGrad)" />
              <path
                d="M 100 70 m -22 0 a 22 22 0 1 0 44 0 a 16 16 0 1 0 -32 0 a 10 10 0 1 0 20 0 a 4 4 0 1 0 -8 0"
                fill="none"
                stroke="#78350f"
                strokeWidth="3.2"
                strokeLinecap="round"
                opacity="0.7"
              />
            </g>

            {/* Equipped Hat */}
            {pet.hat_emoji ? (
              <text
                x="100"
                y="34"
                textAnchor="middle"
                fontSize="24"
                className="gary-pet-hat-svg"
              >
                {pet.hat_emoji}
              </text>
            ) : null}
          </svg>
        </button>
      </div>

      <div className="gary-pet-stats">
        <div className="gary-pet-xp-row">
          <div className="gary-pet-meter-label">
            <span>Experience</span>
            <span>
              {pet.xp} / {xpMax} XP ({xpPct}%)
            </span>
          </div>
          <div
            className="gary-progress-track"
            role="progressbar"
            aria-label="Gary experience progress"
            aria-valuemin={0}
            aria-valuemax={xpMax}
            aria-valuenow={pet.xp}
          >
            <div
              className="gary-progress-fill gary-progress-fill--xp"
              style={{ width: `${xpPct}%` }}
            />
          </div>
        </div>

        <div className="gary-pet-meters">
          <div className="gary-pet-meter">
            <div className="gary-pet-meter-label">
              <span>Happiness</span>
              <span>{happinessPct}%</span>
            </div>
            <div
              className="gary-progress-track"
              role="progressbar"
              aria-label="Gary happiness"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={happinessPct}
            >
              <div
                className="gary-progress-fill gary-progress-fill--happiness"
                style={{ width: `${happinessPct}%` }}
              />
            </div>
          </div>

          <div className="gary-pet-meter">
            <div className="gary-pet-meter-label">
              <span>Fullness</span>
              <span>{hungerPct}%</span>
            </div>
            <div
              className="gary-progress-track"
              role="progressbar"
              aria-label="Gary fullness"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={hungerPct}
            >
              <div
                className={`gary-progress-fill ${
                  hungerPct < 35
                    ? "gary-progress-fill--hungry"
                    : "gary-progress-fill--hunger"
                }`}
                style={{ width: `${hungerPct}%` }}
              />
            </div>
          </div>
        </div>
      </div>

      <div className="gary-pet-actions">
        <button
          type="button"
          className="gary-btn gary-btn--secondary"
          disabled={busyAction !== null}
          onClick={() => void runAction("feed", onFeed, "+25 Fullness · +5 XP")}
        >
          <LeafIcon size={14} />
          <span>{busyAction === "feed" ? "Feeding…" : "Feed"}</span>
        </button>

        <button
          type="button"
          className="gary-btn gary-btn--secondary"
          disabled={busyAction !== null}
          onClick={() => void runAction("pat", onPat, "+15 Joy · +5 XP")}
        >
          <HeartIcon size={14} />
          <span>{busyAction === "pat" ? "Patting…" : "Pat"}</span>
        </button>

        <button
          type="button"
          className="gary-btn gary-btn--ghost"
          disabled={busyAction !== null}
          onClick={() => void runAction("hat", onCycleHat, "Hat swapped")}
        >
          <RefreshIcon size={14} />
          <span>Cycle Hat</span>
        </button>
      </div>
    </section>
  );
}
