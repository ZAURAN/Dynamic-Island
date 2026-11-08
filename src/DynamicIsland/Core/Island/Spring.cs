namespace DynamicIsland.Core.Island;

/// <summary>
/// One damped spring scalar in SwiftUI terms: <c>response</c> is the undamped period (s),
/// <c>dampingFraction</c> is ζ (1 = critical, &lt; 1 bounces). Unit mass:
/// k = (2π / response)², c = 4πζ / response. Interruptible: changing <see cref="Target"/> keeps
/// position and velocity, so a retarget never jumps. Not thread-safe.
/// </summary>
public sealed class Spring
{
    const double MaxSubstep = 1.0 / 120;
    const double RestEpsilon = 0.01;

    double _stiffness, _damping;

    public Spring(double value, double response, double dampingFraction)
    {
        Value = value;
        Target = value;
        Retune(response, dampingFraction);
    }

    public double Value { get; private set; }
    public double Velocity { get; private set; }
    public double Target { get; set; }

    /// <summary>Changes the feel; keeps value and velocity.</summary>
    public void Retune(double response, double dampingFraction)
    {
        response = Math.Max(response, 0.01);
        double omega = 2 * Math.PI / response;
        _stiffness = omega * omega;
        _damping = 2 * Math.Max(dampingFraction, 0) * omega;
    }

    /// <summary>Semi-implicit Euler, substeps ≤ 1/120 s. Returns true while still moving.</summary>
    public bool Step(double dtSeconds)
    {
        if (IsAtRest) { Value = Target; Velocity = 0; return false; }
        if (dtSeconds <= 0) return true;
        int n = (int)Math.Ceiling(dtSeconds / MaxSubstep);
        double h = dtSeconds / n;
        double x = Value, v = Velocity;
        for (int i = 0; i < n; i++)
        {
            double a = -_stiffness * (x - Target) - _damping * v;
            v += a * h;
            x += v * h;
        }
        Value = x;
        Velocity = v;
        if (!IsAtRest) return true;
        Value = Target;
        Velocity = 0;
        return false;
    }

    public bool IsAtRest => Math.Abs(Value - Target) < RestEpsilon && Math.Abs(Velocity) < RestEpsilon;

    /// <summary>Adds velocity: the value swings away from the target and settles back.</summary>
    public void Kick(double velocity) => Velocity += velocity;

    /// <summary>Jumps to <paramref name="value"/> and stops there (target = value).</summary>
    public void Snap(double value)
    {
        Value = value;
        Target = value;
        Velocity = 0;
    }
}
