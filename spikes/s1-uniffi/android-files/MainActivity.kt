package dev.firl.spike

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import uniffi.firl_spike.Counter
import uniffi.firl_spike.NameException
import uniffi.firl_spike.checkedName
import uniffi.firl_spike.hello
import uniffi.firl_spike.slowHello

class MainActivity : ComponentActivity() {
    private val counter = Counter()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme {
                Surface(Modifier.fillMaxSize()) { SpikeScreen(counter) }
            }
        }
    }

    override fun onDestroy() {
        counter.close()
        super.onDestroy()
    }
}

@androidx.compose.runtime.Composable
fun SpikeScreen(counter: Counter) {
    val scope = rememberCoroutineScope()
    var line1 by remember { mutableStateOf(hello("phone")) }
    var line2 by remember { mutableStateOf("Tap to call async Rust") }
    var loading by remember { mutableStateOf(false) }
    var count by remember { mutableStateOf(0uL) }

    Column(Modifier.padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text("Spike S1: Rust inside Android", style = MaterialTheme.typography.titleLarge)
        Text(line1)

        // 1. async: the spinner must keep spinning while Rust sleeps 2 s.
        Button(enabled = !loading, onClick = {
            loading = true
            scope.launch {
                line2 = slowHello("phone", 2000u)
                loading = false
            }
        }) { Text("Async hello (2 s)") }
        if (loading) CircularProgressIndicator()
        Text(line2)

        // 2. errors: Rust Err(...) arrives as a Kotlin exception.
        Button(onClick = {
            line1 = try { checkedName("") } catch (e: NameException) { "Caught: $e" }
        }) { Text("Trigger Rust error") }

        // 3. state that lives in Rust.
        Button(onClick = { count = counter.increment() }) { Text("Rust counter: $count") }
    }
}
