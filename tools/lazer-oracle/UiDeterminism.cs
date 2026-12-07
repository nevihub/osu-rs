using System;
using System.Reflection;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using HarmonyLib;
using osu.Framework.Threading;

namespace LazerOracle
{
    /// <summary>
    /// Makes the order in which drawables load, and so the order in which glyphs and textures enter lazer's texture atlas, the same on every run.
    /// <para>
    /// Without this, <c>LoadComponentAsync</c> runs on the framework's two 4-thread pools, so the HUD's components (counters, the combo, icon fonts,
    /// Torus) load while the update thread runs and ask the font and texture stores for their glyphs in whatever order the threads happen to run.
    /// The atlas packs by arrival, so the position of a glyph in its page changes from run to run, and the page's mip chain (sampled by text and soft
    /// shapes drawn at a scale other than 1) bleeds a different neighbour into it: PNGs differ in text and gradients by up to ~45 levels, most when the
    /// PC is busy (PROVEN: 6 parallel runs of the player target; atlas logs and pixels differ together, and runs with equal atlas positions have equal pixels).
    /// </para>
    /// <para>
    /// The fix, applied to <c>--pixels</c> runs only (tree-only runs already repeat, and inline loading shifts their floats by ~1e-5 px; <c>ORACLE_FREE_LOAD=1</c> turns it off, for comparing): the two <c>LoadComponentsAsync</c> schedulers run each
    /// queued load inline on the thread that queued it, at once. The continuation that hands the loaded drawables to the game scheduler already
    /// runs synchronously (<c>TaskContinuationOptions.ExecuteSynchronously</c>), so a load still reaches the tree on the next update, as before;
    /// only the thread and the order are now fixed. (shortcut: a load blocks the update thread for its length; the oracle's clock is frozen or
    /// stepped by the host, so only wall time grows.)
    /// </para>
    /// </summary>
    public static class UiDeterminism
    {
        private static readonly FieldInfo nameField = typeof(ThreadedTaskScheduler).GetField("name", BindingFlags.NonPublic | BindingFlags.Instance)
                                                      ?? throw new InvalidOperationException("ThreadedTaskScheduler.name not found");

        private static readonly InlineScheduler inline = new InlineScheduler();

        public static void Install()
        {
            if (Environment.GetEnvironmentVariable("ORACLE_FREE_LOAD") == "1") return;

            // ThreadedTaskScheduler.QueueTask has an exception filter, which Harmony cannot copy: patch the call that the loader makes instead
            var harmony = new Harmony("lazer-oracle.determinism");
            harmony.Patch(typeof(TaskFactory).GetMethod("StartNew", new[] { typeof(Action), typeof(CancellationToken), typeof(TaskCreationOptions), typeof(TaskScheduler) })
                          ?? throw new InvalidOperationException("TaskFactory.StartNew(Action, CancellationToken, TaskCreationOptions, TaskScheduler) not found"),
                prefix: new HarmonyMethod(typeof(UiDeterminism), nameof(startNewPrefix)));
        }

        private static void startNewPrefix(ref TaskScheduler scheduler)
        {
            if (scheduler is ThreadedTaskScheduler t && ((string?)nameField.GetValue(t) ?? "").Contains("LoadComponentsAsync"))
                scheduler = inline;
        }

        /// <summary>runs a task on the thread that queued it, at once</summary>
        private sealed class InlineScheduler : TaskScheduler
        {
            protected override void QueueTask(Task task) => TryExecuteTask(task);

            protected override bool TryExecuteTaskInline(Task task, bool taskWasPreviouslyQueued) => TryExecuteTask(task);

            protected override IEnumerable<Task> GetScheduledTasks() => Array.Empty<Task>();
        }
    }
}
