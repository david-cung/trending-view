import {
  BookOpen,
  Brain,
  BrainCircuit,
  Briefcase,
  CircleDot,
  Clapperboard,
  Cpu,
  Dumbbell,
  Film,
  FlaskConical,
  Gamepad2,
  GraduationCap,
  HeartPulse,
  Landmark,
  Layers,
  ListChecks,
  Palette,
  PawPrint,
  Plane,
  Scroll,
  Search,
  ShieldExclamationPoint,
  Sparkles,
  Tag,
  Trees,
  Utensils,
  Video,
  type LucideIcon,
} from 'lucide-react'

// Niche definitions store Lucide kebab-case icon names. Only this curated set is
// bundled; unknown names fall back to a generic tag icon.
const NICHE_ICONS: Record<string, LucideIcon> = {
  briefcase: Briefcase,
  landmark: Landmark,
  cpu: Cpu,
  'brain-circuit': BrainCircuit,
  sparkles: Sparkles,
  'gamepad-2': Gamepad2,
  'circle-dot': CircleDot,
  clapperboard: Clapperboard,
  film: Film,
  'book-open': BookOpen,
  'flask-conical': FlaskConical,
  search: Search,
  'shield-alert': ShieldExclamationPoint,
  'graduation-cap': GraduationCap,
  brain: Brain,
  scroll: Scroll,
  'heart-pulse': HeartPulse,
  dumbbell: Dumbbell,
  plane: Plane,
  utensils: Utensils,
  'paw-print': PawPrint,
  trees: Trees,
  palette: Palette,
  video: Video,
  'list-checks': ListChecks,
  layers: Layers,
  tag: Tag,
}

export const NICHE_ICON_NAMES = Object.keys(NICHE_ICONS)

export function nicheIcon(name: string | null | undefined): LucideIcon {
  return (name && NICHE_ICONS[name]) || Tag
}
