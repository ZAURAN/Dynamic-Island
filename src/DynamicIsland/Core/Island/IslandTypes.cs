namespace DynamicIsland.Core.Island;

public enum IslandMode { Hidden, Idle, Compact, Peek, Expanded }

public enum ActivityKind { Media, Agents, Timer, Shelf, Chat, Volume, Battery, Keyboard, Privacy, Onboarding, Downloads }

/// <summary>Compact presence priorities (spec, story 3).</summary>
public static class Priorities
{
    public const int AgentPermission = 100, TimerFinished = 90, AgentWorking = 70,
                     MediaPlaying = 60, TimerRunning = 50, AgentDone = 40, MediaPaused = 20, None = 0;
}

/// <summary>Shape size in DIP; <c>BottomRadius</c> rounds all four corners (the name predates the floating capsule).</summary>
public readonly record struct IslandSize(double Width, double Height, double BottomRadius);
