using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace LaunchPad.PluginSdk.V2;

/// <summary>LaunchPad plugin API v2 request (camelCase JSON lines over stdin/stdout).</summary>
public sealed class Request
{
    public string Id { get; set; } = "";
    public int ApiVersion { get; set; } = 2;
    public string Method { get; set; } = "";
    public string? Query { get; set; }
    public string? Command { get; set; }
    public string? Value { get; set; }
    public string? ContextPath { get; set; }
    public string? DataDirectory { get; set; }
    public string? WindowTheme { get; set; }
    public string? Language { get; set; }
    public Dictionary<string, string> Settings { get; set; } = new(StringComparer.Ordinal);
}

public sealed class Result
{
    public string Title { get; set; } = "";
    public string? Description { get; set; }
    public string Command { get; set; } = "";
    public string? Value { get; set; }
}

public sealed class Response
{
    public int ApiVersion { get; set; } = 2;
    public string? Id { get; set; }
    public List<Result> Results { get; set; } = new();
    public string? Message { get; set; }
    public string? Action { get; set; }
    public string? Value { get; set; }
}

/// <summary>Source-generated JSON metadata so NativeAOT plugins avoid reflection serialization.</summary>
[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.CamelCase,
    DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull)]
[JsonSerializable(typeof(Request))]
[JsonSerializable(typeof(Response))]
[JsonSerializable(typeof(Result))]
public partial class PluginJsonContext : JsonSerializerContext
{
}

/// <summary>Runs a handler for each JSON request line until stdin closes (call and session lifetimes).</summary>
public static class Runner
{
    public static Task Run(Func<Request, Response> handler)
        => Run(request => Task.FromResult(handler(request)));

    public static async Task Run(Func<Request, Task<Response>> handler)
    {
        Console.InputEncoding = new UTF8Encoding(false);
        Console.OutputEncoding = new UTF8Encoding(false);
        while (true)
        {
            var line = await Console.In.ReadLineAsync().ConfigureAwait(false);
            if (line == null) break;
            line = line.Trim().TrimStart('\uFEFF');
            if (line.Length == 0) continue;
            Request? request;
            try { request = JsonSerializer.Deserialize(line, PluginJsonContext.Default.Request); }
            catch (JsonException) { continue; }
            if (request == null || string.IsNullOrEmpty(request.Id)) continue;
            if (request.Method == "cancel") continue;
            Response response;
            try { response = await handler(request).ConfigureAwait(false); }
            catch (Exception ex) { response = new Response { Message = ex.Message }; }
            response.ApiVersion = 2;
            response.Id = request.Id;
            response.Results ??= new();
            var payload = JsonSerializer.Serialize(response, PluginJsonContext.Default.Response);
            await Console.Out.WriteLineAsync(payload).ConfigureAwait(false);
            await Console.Out.FlushAsync().ConfigureAwait(false);
        }
    }
}
